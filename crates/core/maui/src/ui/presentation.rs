//! Window-owned surfaces with typed results and ordered transient notifications.
use super::SpringTrack;
use crate::{
    AnyElement, AnyView, App, AppContext, Context, IntoElement, Render, SpringConfig, Window, div,
};
use futures::channel::oneshot;
use std::{
    cell::{Cell, RefCell},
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
    /// An absent result, for example when route replacement is vetoed.
    pub fn cancelled() -> Self {
        let (_, rx) = oneshot::channel();
        Self(rx)
    }
    /// Keep the surface visible without consuming its result.
    pub fn detach(self) {}
}
impl<T> Future for Presentation<T> {
    type Output = Option<T>;
    fn poll(mut self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<Self::Output> {
        Pin::new(&mut self.0).poll(cx).map(Result::ok)
    }
}

#[derive(Default)]
struct Lifecycle {
    animation: Cell<Option<(SpringTrack, Option<SpringConfig>)>>,
    closing: Cell<bool>,
    allow_dismiss: RefCell<Option<Rc<dyn Fn() -> bool>>>,
}

struct Entry {
    route: bool,
    scope: super::ScopeSnapshot,
    key: Rc<Lifecycle>,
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
    pub(crate) notice_bounds: Option<crate::Bounds<crate::Pixels>>,
}
impl Presentations {
    pub(crate) fn elements(&self) -> Vec<AnyElement> {
        self.queue
            .front()
            .into_iter()
            .chain(&self.stack)
            .map(|e| e.scope.wrap(e.view.clone()))
            .collect()
    }
    fn close(&mut self, key: &Rc<Lifecycle>, finish: impl FnOnce()) -> bool {
        if key.closing.get() {
            return false;
        }
        let queued = self.queue.front().is_some_and(|e| Rc::ptr_eq(&e.key, key));
        let entry = if queued {
            self.queue.front()
        } else {
            self.stack.last()
        };
        let Some(entry) = entry.filter(|e| Rc::ptr_eq(&e.key, key)) else {
            return false;
        };
        finish();
        if let Some((track, Some(_))) = key.animation.get()
            && track.state().position > 0.
        {
            // Resolve immediately, retaining only the outgoing presentation.
            key.closing.set(true);
            (entry.cancel)();
        } else if queued {
            self.queue.pop_front();
        } else {
            self.stack.pop();
        }
        true
    }
}

/// A one-use result sender. Stale calls cannot pop a different page or window.
pub struct Response<T> {
    key: Rc<Lifecycle>,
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
impl Lifecycle {
    fn accepts_dismissal(&self) -> bool {
        self.allow_dismiss
            .borrow()
            .as_ref()
            .is_none_or(|guard| guard())
    }
}
impl<T> Response<T> {
    /// Register a guard for Back, Escape, gestures and programmatic dismissal.
    /// Completing with an explicit result remains possible, e.g. after saving.
    pub fn on_dismiss_request(&self, guard: impl Fn() -> bool + 'static) {
        *self.key.allow_dismiss.borrow_mut() = Some(Rc::new(guard));
    }
    /// Animate a presented surface from 0 (hidden) to 1 (shown) and back.
    /// Call once in the presentation builder on each render. Results are
    /// delivered immediately. The next queued notice starts after the exit.
    pub fn transition(
        &self,
        enter: Option<SpringConfig>,
        exit: Option<SpringConfig>,
        w: &Window,
        cx: &App,
    ) -> f32 {
        let mut track = self
            .key
            .animation
            .get()
            .map_or_else(|| SpringTrack::new(0.), |a| a.0);
        if self.is_closing() {
            return track.state().position.clamp(0., 1.);
        }
        let position = track.sample(1., enter, w, cx);
        let exit = exit.filter(|_| !cx.reduce_motion() && !w.system_preferences().reduce_motion);
        self.key.animation.set(Some((track, exit)));
        position.clamp(0., 1.)
    }

    /// Whether the result has been delivered and the exit is playing.
    pub fn is_closing(&self) -> bool {
        self.key.closing.get()
    }

    /// Finish with a value. Returns false if a later surface is in front.
    pub fn finish(&self, value: T, w: &mut Window) -> bool {
        if !w.presentations.close(&self.key, || {
            if let Some(tx) = self.send.borrow_mut().take() {
                let _ = tx.send(value);
            }
        }) {
            return false;
        }
        w.refresh();
        true
    }
    /// Dismiss without submitting.
    pub fn dismiss(&self, w: &mut Window) -> bool {
        if !w
            .presentations
            .stack
            .last()
            .is_some_and(|e| Rc::ptr_eq(&e.key, &self.key))
            && !w
                .presentations
                .queue
                .front()
                .is_some_and(|e| Rc::ptr_eq(&e.key, &self.key))
        {
            return false;
        }
        if self.is_closing()
            || !self.key.accepts_dismissal()
            || !w.presentations.close(&self.key, || {})
        {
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
        self.present_inner(cx, false, false, build)
    }
    /// Show one transient surface at a time in insertion order. Its timers
    /// and animations start when it becomes visible, not when it is queued.
    pub fn enqueue_notice<T: 'static, E: IntoElement>(
        &mut self,
        cx: &mut App,
        build: impl Fn(Response<T>, &mut Window, &mut App) -> E + 'static,
    ) -> Presentation<T> {
        self.present_inner(cx, true, false, build)
    }
    /// Push onto the route stack. Queued notices and transient overlays do not count as routes.
    pub fn push_route<T: 'static, E: IntoElement>(
        &mut self,
        cx: &mut App,
        build: impl Fn(Response<T>, &mut Window, &mut App) -> E + 'static,
    ) -> Presentation<T> {
        self.present_inner(cx, false, true, build)
    }
    /// Number of full routes above the root.
    pub fn route_depth(&self) -> usize {
        self.presentations
            .stack
            .iter()
            .filter(|e| e.route && !e.key.closing.get())
            .count()
    }
    /// Pop routes and their child surfaces, resolving outstanding results as cancelled.
    pub fn pop_routes_to(&mut self, depth: usize) {
        self.try_pop_routes_to(depth);
    }
    /// Check every affected guard before mutating the stack. A refusal keeps
    /// all pending results and their owning routes intact.
    pub fn try_pop_routes_to(&mut self, depth: usize) -> bool {
        if let Some((index, _)) = self
            .presentations
            .stack
            .iter()
            .enumerate()
            .filter(|(_, e)| e.route && !e.key.closing.get())
            .nth(depth)
        {
            if self.presentations.stack[index..]
                .iter()
                .rev()
                .any(|e| !e.key.closing.get() && !e.key.accepts_dismissal())
            {
                return false;
            }
            self.presentations.stack.truncate(index);
            self.refresh();
        }
        true
    }
    fn present_inner<T: 'static, E: IntoElement>(
        &mut self,
        cx: &mut App,
        queued: bool,
        route: bool,
        build: impl Fn(Response<T>, &mut Window, &mut App) -> E + 'static,
    ) -> Presentation<T> {
        let (tx, rx) = oneshot::channel();
        let key = Rc::new(Lifecycle::default());
        let send = Rc::new(RefCell::new(Some(tx)));
        let response = Response {
            key: key.clone(),
            send: send.clone(),
        };
        let view = cx.new(|_| {
            Surface(Box::new(move |w, cx| {
                // Drive exit here even if the builder switches to other content.
                let lifecycle = &response.key;
                if lifecycle.closing.get()
                    && let Some((mut track, exit)) = lifecycle.animation.get()
                {
                    let position = track.sample(0., exit, w, cx);
                    if position <= 0.001 {
                        let key = lifecycle.clone();
                        w.defer(cx, move |w, _| {
                            if queued {
                                // A clear followed by enqueue may have replaced the front.
                                if w.presentations
                                    .queue
                                    .front()
                                    .is_some_and(|e| Rc::ptr_eq(&e.key, &key))
                                {
                                    w.presentations.queue.pop_front();
                                }
                            } else {
                                w.presentations.stack.retain(|e| !Rc::ptr_eq(&e.key, &key));
                            }
                            w.refresh();
                        });
                        return div().into_any_element();
                    }
                    lifecycle.animation.set(Some((track, exit)));
                }
                let child = build(response.clone(), w, cx).into_any_element();
                if queued {
                    // An absolutely positioned notice needs a containing block. The
                    // root itself is sized by the window, not by the notice.
                    use crate::prelude::*;
                    div().relative().size_full().child(child).into_any_element()
                } else {
                    child
                }
            }))
        });
        let entry = Entry {
            scope: self.capture_scope(),
            route,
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
        let Some(entry) = self.presentations.stack.last() else {
            return false;
        };
        let key = entry.key.clone();
        if key.closing.get() || !key.accepts_dismissal() || !self.presentations.close(&key, || {}) {
            return false;
        }
        self.refresh();
        true
    }
    /// Reserve the unobstructed area for transient content during prepaint.
    pub fn set_notice_bounds(&mut self, bounds: crate::Bounds<crate::Pixels>) {
        self.presentations.notice_bounds = Some(bounds);
    }
    /// The active content area clipped to keyboard and system insets.
    pub fn notice_bounds(&self) -> crate::Bounds<crate::Pixels> {
        let visible = self.fully_visible_bounds();
        self.presentations
            .notice_bounds
            .map(|b| b.intersect(&visible))
            .filter(|b| !b.is_empty())
            .unwrap_or(visible)
    }
    /// Close the current notice without cancelling queued notices.
    pub fn dismiss_notice(&mut self) -> bool {
        let Some(key) = self.presentations.queue.front().map(|e| e.key.clone()) else {
            return false;
        };
        let result = self.presentations.close(&key, || {});
        if result {
            self.refresh()
        }
        result
    }
    /// Cancel both visible and pending transient surfaces.
    pub fn clear_notices(&mut self) {
        self.presentations.queue.clear();
        self.refresh()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TestAppContext;
    use futures::FutureExt;
    use std::time::Duration;

    struct Root;
    impl Render for Root {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
        }
    }

    #[crate::test]
    fn response_resolves_once_and_exit_cannot_remove_a_newer_surface(cx: &mut TestAppContext) {
        let (_, cx) = cx.add_window_view(|_, _| Root);
        let saved = Rc::new(RefCell::new(None));
        let capture = saved.clone();
        let result = cx.update(|w, cx| {
            w.present_surface(cx, move |reply, w, cx| {
                reply.transition(None, Some(SpringConfig::new(400., 40., 1.)), w, cx);
                capture.replace(Some(reply));
                div()
            })
        });
        cx.run_until_parked();
        let response = saved.borrow().clone().unwrap();
        cx.update(|w, _| {
            assert!(response.finish(42, w));
            assert!(!response.finish(7, w));
            assert!(!response.dismiss(w));
            assert!(response.is_closing());
            assert_eq!(w.presentations.stack.len(), 1);
        });
        assert_eq!(result.now_or_never(), Some(Some(42)));
        let next = cx.update(|w, cx| w.present_surface(cx, |_: Response<()>, _, _| div()));
        cx.run_until_parked();
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.update(|w, cx| {
            w.simulate_next_frame(cx);
            w.draw(cx).clear(cx);
        });
        cx.run_until_parked();
        cx.update(|w, _| {
            assert_eq!(w.presentations.stack.len(), 1);
            assert!(!response.dismiss(w));
            assert!(w.dismiss_presented());
            assert!(w.presentations.stack.is_empty());
        });
        assert_eq!(next.now_or_never(), Some(None));
    }

    #[crate::test]
    fn disabling_a_spring_discards_its_velocity(cx: &mut TestAppContext) {
        let (_, cx) = cx.add_window_view(|_, _| Root);
        let mut track = SpringTrack::new(0.);
        track.set(12., 350.);
        cx.update(|w, cx| {
            assert_eq!(track.sample(42., None, w, cx), 42.);
            assert_eq!(track.state().velocity, 0.);
            assert_eq!(
                track.sample(42., Some(SpringConfig::new(100., 20., 1.)), w, cx),
                42.
            );
        });
    }
}

/// View-owned navigation history for an embedded navigator. The application
/// chooses stable route identifiers and decides where to persist the snapshot.
/// A restored history never contains callbacks or in-flight overlay responses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RouteStack<R> {
    root: R,
    children: Vec<R>,
}
impl<R> RouteStack<R> {
    /// A stack always has a root.
    pub fn new(root: R) -> Self {
        Self {
            root,
            children: vec![],
        }
    }
    /// Restore a nonempty path in root-to-leaf order.
    pub fn restore(path: impl IntoIterator<Item = R>) -> Option<Self> {
        let mut path = path.into_iter();
        Some(Self {
            root: path.next()?,
            children: path.collect(),
        })
    }
    /// The visible route.
    pub fn current(&self) -> &R {
        self.children.last().unwrap_or(&self.root)
    }
    /// Enumerate the identifiers to save, including the root.
    pub fn path(&self) -> impl Iterator<Item = &R> {
        std::iter::once(&self.root).chain(&self.children)
    }
    /// Push an identifier onto this stack only.
    pub fn push(&mut self, route: R) {
        self.children.push(route)
    }
    /// Whether a back action can be consumed.
    pub fn can_pop(&self) -> bool {
        !self.children.is_empty()
    }
    /// Pop only after the active page grants permission.
    pub fn pop_if(&mut self, allow: impl FnOnce(&R) -> bool) -> Option<R> {
        if !allow(self.children.last()?) {
            return None;
        }
        self.children.pop()
    }
    /// Return to the previous route.
    pub fn pop(&mut self) -> Option<R> {
        self.pop_if(|_| true)
    }
}
#[cfg(test)]
mod history_tests {
    use super::RouteStack;
    #[test]
    fn restore_and_intercept_nested_back() {
        let mut history = RouteStack::restore(["root", "edit"]).unwrap();
        assert_eq!(history.pop_if(|_| false), None);
        assert_eq!(history.current(), &"edit");
        assert_eq!(history.pop(), Some("edit"));
        assert!(!history.can_pop());
        assert_eq!(history.pop(), None);
        assert!(RouteStack::<u8>::restore([]).is_none());
    }
}
