use super::{MauiEvent, Status, Surface, lookup};
use maui::{App, AppContext, Context, Entity, Render, Window};
use std::sync::{Arc, atomic::Ordering};

/// A view driven by batches submitted to a single MAUI window handle.
pub struct ForeignView(pub(super) Arc<Surface>);

impl Drop for ForeignView {
    fn drop(&mut self) {
        self.0.close();
    }
}

impl Render for ForeignView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl maui::IntoElement {
        use maui::IntoElement;
        let weak = Arc::downgrade(&self.0);
        let Ok(scene) = self.0.lock() else {
            return maui::div().into_any_element();
        };
        scene.element(move |event| {
            if let Some(surface) = weak.upgrade()
                && let Ok(current) = surface.lock()
                && current
                    .activation(event.node)
                    .is_ok_and(|live| live.binding == event.binding)
                && let Err(Status::QueueFull) = surface.activate(event)
            {
                surface.overflow.store(true, Ordering::Release);
            }
        })
    }
}

impl Surface {
    pub(super) fn claim_view(&self) -> Result<(), Status> {
        if self.tx.is_closed() {
            return Err(Status::Closed);
        }
        if self.bound.swap(true, Ordering::AcqRel) {
            return Err(Status::Busy);
        }
        Ok(())
    }

    pub(super) fn ready(&self) {
        let revision = self.lock().map(|scene| scene.revision()).unwrap_or(0);
        if self
            .tx
            .try_send(MauiEvent {
                window: self.id,
                revision,
                kind: 2,
                ..Default::default()
            })
            .is_err()
        {
            self.overflow.store(true, Ordering::Release);
        }
    }
}

/// Bind a C window handle to an existing MAUI application on its UI thread.
/// Keep the returned entity as a child or window root. Only one view may consume
/// redraws for each handle. Dropping it closes the queue. The owner still calls
/// `maui_window_destroy` to release the handle.
pub fn bind_view(window: u64, cx: &mut App) -> Result<Entity<ForeignView>, Status> {
    let surface = lookup(window)?;
    surface.claim_view()?;
    let frames = surface.frames.clone();
    let view = cx.new(|cx: &mut Context<ForeignView>| {
        // The bounded redraw queue coalesces submissions. The task holds a weak
        // entity so that removing the view also wakes a suspended receiver.
        cx.spawn(async move |weak, cx| {
            loop {
                let closed = frames.recv().await.is_err();
                if weak.update(cx, |_, cx| cx.notify()).is_err() || closed {
                    break;
                }
            }
        })
        .detach();
        ForeignView(surface.clone())
    });
    surface.ready();
    Ok(view)
}
