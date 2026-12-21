use super::{MauiCapabilityState, MauiDetailedEvent, MauiEvent, Status, Surface, lookup};
use maui::{App, AppContext, Context, Entity, Render, Window};
use maui_bridge::{Interaction, ViewHandlers};
use std::rc::Rc;
use std::sync::{Arc, atomic::Ordering};

/// A view driven by batches submitted to a single MAUI window handle.
pub struct ForeignView {
    surface: Arc<Surface>,
    observers: Option<(maui::WindowId, [maui::Subscription; 4])>,
}

impl ForeignView {
    pub(super) fn new(surface: Arc<Surface>) -> Self {
        surface.notice(2);
        Self {
            surface,
            observers: None,
        }
    }
}
impl Drop for ForeignView {
    fn drop(&mut self) {
        self.surface.close();
    }
}

impl Render for ForeignView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl maui::IntoElement {
        use maui::IntoElement;
        let id = window.window_handle().window_id();
        if self
            .observers
            .as_ref()
            .is_none_or(|(previous, _)| *previous != id)
        {
            let weak = Arc::downgrade(&self.surface);
            self.observers = Some((
                id,
                [
                    cx.observe_window_activation(window, |view, w, _| {
                        view.surface.update_capabilities(w)
                    }),
                    cx.observe_window_visibility(window, |view, _, w, _| {
                        view.surface.update_capabilities(w)
                    }),
                    cx.observe_window_appearance(window, |view, w, _| {
                        view.surface.update_capabilities(w)
                    }),
                    cx.on_window_closed(move |_, closed| {
                        if closed == id
                            && let Some(surface) = weak.upgrade()
                        {
                            surface.close();
                        }
                    }),
                ],
            ));
        }
        self.surface.update_capabilities(window);
        let observer = Arc::downgrade(&self.surface);
        let list = observer.clone();
        let editor = Arc::downgrade(&self.surface);
        let weak = Arc::downgrade(&self.surface);
        let Ok(scene) = self.surface.lock() else {
            return maui::div().into_any_element();
        };
        scene.element(ViewHandlers {
            activate: Rc::new(move |event| {
                if let Some(surface) = weak.upgrade()
                    && let Ok(current) = surface.lock()
                    && current
                        .activation(event.node)
                        .is_ok_and(|live| live.binding == event.binding)
                    && let Err(Status::QueueFull) = surface.activate(event)
                {
                    surface.overflow.store(true, Ordering::Release);
                }
            }),
            edit: Rc::new(move |id, binding, previous, text| {
                let Some(surface) = editor.upgrade() else {
                    return false;
                };
                let Ok(mut current) = surface.lock() else {
                    return false;
                };
                let result = current.edit(id, binding, previous, text);
                let _ = surface.redraw.try_send(());
                let Ok(event) = result else { return false };
                if let Err(Status::QueueFull) = surface.publish(event, 4) {
                    surface.overflow.store(true, Ordering::Release);
                }
                true
            }),
            read: Rc::new(move |visit| {
                if let Some(surface) = list.upgrade()
                    && let Ok(scene) = surface.lock()
                {
                    visit(&scene)
                }
            }),
            interact: Rc::new(move |event, interaction| {
                let Some(surface) = observer.upgrade() else {
                    return;
                };
                let Ok(scene) = surface.lock() else { return };
                let kind = interaction.kind();
                if !scene
                    .listener(event.node, kind)
                    .is_some_and(|e| e.binding == event.binding)
                {
                    return;
                }
                let mut record = MauiDetailedEvent::from(MauiEvent {
                    window: surface.id,
                    revision: event.revision,
                    request: event.request.0.get(),
                    node: event.node.get(),
                    kind: kind.into(),
                    binding: event.binding.get(),
                    reserved: 0,
                });
                match interaction {
                    Interaction::Focus(active) => record.phase = active.into(),
                    Interaction::KeyDown(event) => {
                        record.phase = event.is_held.into();
                        record.keystroke(&event.keystroke);
                    }
                    Interaction::KeyUp(event) => record.keystroke(&event.keystroke),
                    Interaction::Pinch(event) => {
                        use maui::TouchPhase::*;
                        record.phase = match event.phase {
                            Started => 0,
                            Moved => 1,
                            Ended => 2,
                            Cancelled => 3,
                        };
                        record.delta = event.delta;
                        record.x = event.position.x.into();
                        record.y = event.position.y.into();
                        record.modifiers = modifiers(event.modifiers);
                    }
                }
                if surface.tx.try_send(record).is_err() {
                    surface.overflow.store(true, Ordering::Release)
                }
            }),
        })
    }
}

impl Surface {
    // Suspended or hidden windows may never paint another frame.
    fn update_capabilities(&self, window: &Window) {
        if self.tx.is_closed() {
            return;
        }
        let state = window.capability_state();
        let current = MauiCapabilityState {
            mounted: 1,
            supported: state.supported.bits(),
            pending: state.pending.bits(),
            inactive: state.inactive.bits(),
        };
        let changed = if let Ok(mut previous) = self.capabilities.lock() {
            let changed = *previous != current;
            *previous = current;
            changed
        } else {
            false
        };
        if changed {
            self.notice(9)
        }
    }

    pub(super) fn claim_view(&self) -> Result<(), Status> {
        if self.tx.is_closed() {
            return Err(Status::Closed);
        }
        if self.bound.swap(true, Ordering::AcqRel) {
            return Err(Status::Busy);
        }
        Ok(())
    }

    fn notice(&self, kind: u32) {
        let revision = self.lock().map(|scene| scene.revision()).unwrap_or(0);
        if self
            .tx
            .try_send(
                MauiEvent {
                    window: self.id,
                    revision,
                    kind,
                    ..Default::default()
                }
                .into(),
            )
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
        ForeignView::new(surface.clone())
    });
    Ok(view)
}

fn modifiers(m: maui::Modifiers) -> u32 {
    m.shift as u32
        | (m.control as u32) << 1
        | (m.alt as u32) << 2
        | (m.platform as u32) << 3
        | (m.function as u32) << 4
}

impl MauiDetailedEvent {
    fn keystroke(&mut self, key: &maui::Keystroke) {
        self.modifiers = modifiers(key.modifiers);
        let len = key
            .key
            .floor_char_boundary(self.key.len().min(key.key.len()));
        self.key[..len].copy_from_slice(&key.key.as_bytes()[..len]);
        self.key_len = len as u32;
    }
}
