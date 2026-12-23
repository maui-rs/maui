//! Window-owned surfaces with typed results and ordered transient notifications.
use crate::{AnyElement, AnyView, App, AppContext, Context, IntoElement, Render, Window};
use futures::channel::oneshot;
use std::{
    cell::RefCell,
    collections::VecDeque,
    future::Future,
    pin::Pin,
    rc::Rc,
    task::{Context as TaskContext, Poll},
};

/// Result of a presentation. Dismissal or window teardown resolves to `None`.
#[must_use = "await the result or call detach for fire-and-forget surfaces"]
pub struct Presentation<T>(oneshot::Receiver<T>);
impl<T> Presentation<T> {
    /// Keep the surface visible without consuming its result.
    pub fn detach(self) {}
}
impl<T> Future for Presentation<T> {
    type Output = Option<T>;
    fn poll(mut self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<Self::Output> {
        Pin::new(&mut self.0).poll(cx).map(Result::ok)
    }
}

struct Entry {
    key: Rc<()>,
    view: AnyView,
    cancel: Box<dyn Fn()>,
}
impl Drop for Entry {
    fn drop(&mut self) {
        (self.cancel)()
    }
}

#[derive(Default)]
pub(crate) struct Presentations {
    stack: Vec<Entry>,
    queue: VecDeque<Entry>,
}
impl Presentations {
    pub(crate) fn elements(&self) -> Vec<AnyElement> {
        self.queue
            .front()
            .into_iter()
            .chain(&self.stack)
            .map(|e| e.view.clone().into_any_element())
            .collect()
    }
    fn remove(&mut self, key: &Rc<()>) -> Option<Entry> {
        if self.queue.front().is_some_and(|e| Rc::ptr_eq(&e.key, key)) {
            return self.queue.pop_front();
        }
        if self.stack.last().is_some_and(|e| Rc::ptr_eq(&e.key, key)) {
            return self.stack.pop();
        }
        None
    }
}

/// A one-use result sender. Stale calls cannot pop a different page or window.
pub struct Response<T> {
    key: Rc<()>,
    send: Rc<RefCell<Option<oneshot::Sender<T>>>>,
}
impl<T> Clone for Response<T> {
    fn clone(&self) -> Self {
        Self {
            key: self.key.clone(),
            send: self.send.clone(),
        }
    }
}
impl<T> Response<T> {
    /// Finish with a value. Returns false if a later surface is in front.
    pub fn finish(&self, value: T, w: &mut Window) -> bool {
        let Some(entry) = w.presentations.remove(&self.key) else {
            return false;
        };
        if let Some(tx) = self.send.borrow_mut().take() {
            let _ = tx.send(value);
        }
        drop(entry);
        w.refresh();
        true
    }
    /// Dismiss without submitting.
    pub fn dismiss(&self, w: &mut Window) -> bool {
        if w.presentations.remove(&self.key).is_none() {
            return false;
        }
        w.refresh();
        true
    }
}
type Builder = Box<dyn Fn(&mut Window, &mut App) -> AnyElement>;
struct Surface(Builder);
impl Render for Surface {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        (self.0)(w, cx)
    }
}

impl Window {
    /// Present a view above the current window. The builder is called on
    /// every redraw. Use a modal scope in the builder for blocking surfaces.
    pub fn present_surface<T: 'static, E: IntoElement>(
        &mut self,
        cx: &mut App,
        build: impl Fn(Response<T>, &mut Window, &mut App) -> E + 'static,
    ) -> Presentation<T> {
        self.present_inner(cx, false, build)
    }
    /// Show one transient surface at a time in insertion order. Its timers
    /// and animations start when it becomes visible, not when it is queued.
    pub fn enqueue_notice<T: 'static, E: IntoElement>(
        &mut self,
        cx: &mut App,
        build: impl Fn(Response<T>, &mut Window, &mut App) -> E + 'static,
    ) -> Presentation<T> {
        self.present_inner(cx, true, build)
    }
    fn present_inner<T: 'static, E: IntoElement>(
        &mut self,
        cx: &mut App,
        queued: bool,
        build: impl Fn(Response<T>, &mut Window, &mut App) -> E + 'static,
    ) -> Presentation<T> {
        let (tx, rx) = oneshot::channel();
        let key = Rc::new(());
        let send = Rc::new(RefCell::new(Some(tx)));
        let response = Response {
            key: key.clone(),
            send: send.clone(),
        };
        let view = cx.new(|_| {
            Surface(Box::new(move |w, cx| {
                build(response.clone(), w, cx).into_any_element()
            }))
        });
        let entry = Entry {
            key,
            view: view.into(),
            cancel: Box::new(move || {
                send.borrow_mut().take();
            }),
        };
        if queued {
            self.presentations.queue.push_back(entry)
        } else {
            self.presentations.stack.push(entry)
        }
        self.refresh();
        Presentation(rx)
    }

    /// Dismiss the top presented surface, leaving queued notices intact.
    pub fn dismiss_presented(&mut self) -> bool {
        if self.presentations.stack.pop().is_none() {
            return false;
        }
        self.refresh();
        true
    }
    /// Cancel both visible and pending transient surfaces.
    pub fn clear_notices(&mut self) {
        self.presentations.queue.clear();
        self.refresh()
    }
}
