//! Scrollbar gestures shared by ordinary and virtualized viewports.
use crate::{
    App, Bounds, ElementId, HitboxBehavior, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, ScrollHandle, TouchDragEvent, TouchPhase, Window, canvas, point,
    prelude::*, px, size,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

/// When to show the thumb of an overlay scrollbar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScrollbarVisibility {
    /// Show on scrolling, pointer movement at the edge and dragging.
    #[default]
    Auto,
    /// Use the platform's scrollbar preference.
    System,
    /// Show whenever there is content to scroll.
    Always,
    /// Leave scrolling to the viewport with no draggable overlay.
    Hidden,
}

#[derive(Default)]
struct ScrollbarState {
    grab: Cell<Option<Pixels>>,
    offset: Cell<Option<Pixels>>,
    pointer: Cell<Option<crate::Point<Pixels>>>,
    active: Cell<Option<crate::Instant>>,
    wake: RefCell<Option<crate::Task<()>>>,
}

impl ScrollbarState {
    fn end_drag(&self, owner: crate::EntityId, cx: &mut App) {
        if self.grab.take().is_some() {
            self.active.set(Some(cx.background_executor().now()));
            cx.notify(owner);
        }
    }

    fn opacity(
        self: &Rc<Self>,
        offset: Pixels,
        auto: bool,
        fade: Duration,
        w: &Window,
        cx: &App,
    ) -> f32 {
        const HOLD: Duration = Duration::from_millis(650);
        let now = cx.background_executor().now();
        if self
            .offset
            .replace(Some(offset))
            .is_some_and(|old| old != offset)
        {
            self.active.set(Some(now));
        }
        if !auto || self.grab.get().is_some() {
            self.wake.take();
            return 1.;
        }
        let Some(active) = self.active.get() else {
            return 0.;
        };
        let elapsed = now.saturating_duration_since(active);
        if elapsed < HOLD {
            // Keep one timer. New scroll events can move the deadline without
            // requiring a redraw or another task at the old deadline.
            let mut wake = self.wake.borrow_mut();
            if wake.is_none() {
                let owner = w.current_view();
                let state = Rc::downgrade(self);
                let executor = cx.background_executor().clone();
                *wake = Some(w.spawn(cx, async move |cx| {
                    while let Some(active) = state.upgrade().and_then(|s| s.active.get()) {
                        let elapsed = executor.now().saturating_duration_since(active);
                        if elapsed >= HOLD {
                            break;
                        }
                        executor.timer(HOLD - elapsed).await;
                    }
                    if let Some(state) = state.upgrade() {
                        // notify can redraw synchronously, including a new scroll.
                        if let Some(task) = state.wake.take() {
                            task.detach();
                        }
                        let _ = cx.update(|_, cx| cx.notify(owner));
                    }
                }));
            }
            return 1.;
        }
        self.wake.take();
        if fade.is_zero()
            || cx.reduce_motion()
            || w.system_preferences().reduce_motion
            || elapsed - HOLD >= fade
        {
            self.active.set(None);
            return 0.;
        }
        w.request_animation_frame();
        let t = (elapsed - HOLD).as_secs_f32() / fade.as_secs_f32();
        1. - t * t * (3. - 2. * t)
    }
}

type Paint = Box<dyn FnOnce(Bounds<Pixels>, &mut Window, &mut App)>;

/// A vertical scrollbar overlay. The parent supplies the same scroll handle
/// as its viewport, and paints a thumb inside the provided hit target.
#[derive(crate::IntoElement)]
pub struct Scrollbar {
    id: ElementId,
    handle: ScrollHandle,
    width: Pixels,
    minimum: Pixels,
    visibility: ScrollbarVisibility,
    fade: Duration,
    paint: Paint,
}
impl Scrollbar {
    /// Create a scrollbar for the trailing edge of a relatively positioned container.
    pub fn new(
        id: impl Into<ElementId>,
        handle: &ScrollHandle,
        paint: impl FnOnce(Bounds<Pixels>, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            handle: handle.clone(),
            width: px(12.),
            minimum: px(24.),
            visibility: ScrollbarVisibility::Auto,
            fade: Duration::from_millis(220),
            paint: Box::new(paint),
        }
    }

    /// Control automatic hiding without changing the viewport's scrolling behavior.
    pub fn visibility(mut self, visibility: ScrollbarVisibility) -> Self {
        self.visibility = visibility;
        self
    }

    /// Set the fade duration after scrolling stops. Zero hides without fading.
    pub fn fade_duration(mut self, duration: Duration) -> Self {
        self.fade = duration;
        self
    }

    /// Choose the width of the draggable hit area and the minimum thumb length.
    pub fn dimensions(mut self, width: Pixels, minimum: Pixels) -> Self {
        self.width = width.max(px(1.));
        self.minimum = minimum.max(px(1.));
        self
    }
}
impl RenderOnce for Scrollbar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let rtl = window.system_preferences().right_to_left;
        let auto = match self.visibility {
            ScrollbarVisibility::System => cx.should_auto_hide_scrollbars(),
            ScrollbarVisibility::Auto => true,
            _ => false,
        };
        let state = window
            .use_keyed_state((self.id, "scrollbar"), cx, |_, _| {
                Rc::new(ScrollbarState::default())
            })
            .read(cx)
            .clone();
        let handle = self.handle;
        canvas(
            |bounds, w, _| w.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |b, hit, w, cx| {
                let h = b.size.height;
                let max = handle.max_offset().y;
                if h <= px(1.) || max <= px(0.) || self.visibility == ScrollbarVisibility::Hidden {
                    state.grab.set(None);
                    state.pointer.set(None);
                    state.offset.set(None);
                    state.active.set(None);
                    state.wake.take();
                    return;
                }
                let length = (h * (h / (h + max))).max(self.minimum).min(h - px(1.));
                let travel = h - length;
                let offset = travel * (-handle.offset().y / max).clamp(0., 1.);
                let rect =
                    Bounds::new(b.origin + point(px(0.), offset), size(b.size.width, length));
                let opacity = state.opacity(handle.offset().y, auto, self.fade, w, cx);
                let owner = w.current_view();
                if auto {
                    let edge = hit.clone();
                    let hover = state.clone();
                    w.on_mouse_event(move |ev: &MouseMoveEvent, phase, w, cx| {
                        if phase.bubble() && !ev.dragging() {
                            let position = edge.is_hovered(w).then_some(ev.position);
                            if hover.pointer.replace(position) != position && position.is_some() {
                                hover.active.set(Some(cx.background_executor().now()));
                                cx.notify(owner);
                            }
                        }
                    });
                }
                // A hidden thumb neither paints nor takes presses or touch
                // drags away from controls at the trailing edge.
                if opacity <= 0. {
                    return;
                }
                w.with_element_opacity(Some(opacity), |w| (self.paint)(rect, w, cx));
                let active = state.clone();
                let move_to = Rc::new(
                    move |y: Pixels, begin: Option<Pixels>, w: &mut Window, cx: &mut App| {
                        if let Some(origin) = begin {
                            let grab = if (rect.top()..=rect.bottom()).contains(&origin) {
                                origin - rect.top()
                            } else {
                                length / 2.
                            };
                            active.grab.set(Some(grab));
                            cx.notify(owner);
                        }
                        if let Some(grab) = active.grab.get() {
                            let next = -max * ((y - b.top() - grab) / travel).clamp(0., 1.);
                            let old = handle.offset();
                            if next != old.y {
                                handle.set_offset(point(old.x, next));
                                cx.notify(owner);
                            }
                            w.prevent_default();
                            cx.stop_propagation();
                        }
                    },
                );
                let down = move_to.clone();
                let touch_hit = hit.clone();
                w.on_mouse_event(move |ev: &MouseDownEvent, phase, w, cx| {
                    if phase.bubble() && hit.is_hovered(w) && ev.button == MouseButton::Left {
                        down(ev.position.y, Some(ev.position.y), w, cx)
                    }
                });
                let moving = state.clone();
                let on_move = move_to.clone();
                w.on_mouse_event(move |ev: &MouseMoveEvent, phase, w, cx| {
                    if phase.capture() && moving.grab.get().is_some() {
                        if ev.dragging() {
                            on_move(ev.position.y, None, w, cx);
                        } else {
                            moving.end_drag(owner, cx);
                        }
                    }
                });
                let up = state.clone();
                w.on_mouse_event(move |ev: &MouseUpEvent, phase, _, cx| {
                    if phase.capture() && ev.button == MouseButton::Left {
                        up.end_drag(owner, cx);
                    }
                });
                w.on_mouse_event(move |ev: &TouchDragEvent, phase, w, cx| {
                    if !phase.bubble() {
                        return;
                    }
                    match ev.phase {
                        TouchPhase::Started
                            if b.contains(&ev.start_position) && touch_hit.is_hovered(w) =>
                        {
                            move_to(ev.position.y, Some(ev.start_position.y), w, cx)
                        }
                        TouchPhase::Moved => move_to(ev.position.y, None, w, cx),
                        TouchPhase::Started => {}
                        TouchPhase::Ended | TouchPhase::Cancelled => state.end_drag(owner, cx),
                    }
                });
            },
        )
        .absolute()
        .top_0()
        .when(rtl, |el| el.left_0())
        .when(!rtl, |el| el.right_0())
        .h_full()
        .w(self.width)
    }
}

/// Share vertical wheel, touch and accessibility scroll deltas with a header.
/// Descendant scrollables use the gesture first and pass the remainder to
/// the named viewport. The callback receives the current
/// (non-positive) scroll offset and the requested delta. Return the part of
/// the delta that should still reach the viewport.
#[derive(Clone)]
pub struct ScrollCoordinator {
    handle: ScrollHandle,
    consumed: Rc<Cell<Pixels>>,
    split: Rc<dyn Fn(Pixels, Pixels, &mut Window, &mut App) -> Pixels>,
}
impl PartialEq for ScrollCoordinator {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.split, &other.split)
    }
}
impl ScrollCoordinator {
    /// Create a link to the active scrollable body.
    pub fn new(
        handle: &ScrollHandle,
        split: impl Fn(Pixels, Pixels, &mut Window, &mut App) -> Pixels + 'static,
    ) -> Self {
        Self {
            handle: handle.clone(),
            split: Rc::new(split),
            consumed: Rc::default(),
        }
    }
    /// Apply to a subtree containing the tracked viewport.
    pub fn scope(self, body: impl IntoElement) -> super::Scope {
        super::scope(self, body)
    }

    pub(crate) fn for_viewport(handle: Option<&ScrollHandle>, w: &Window) -> Option<Self> {
        let handle = handle?;
        w.inherited::<Self>()
            .filter(|link| link.handle.same_as(handle))
            .cloned()
    }
    // Capture runs before all bubble listeners, including for replayed views.
    pub(crate) fn begin(&self) {
        self.consumed.set(px(0.))
    }
    pub(crate) fn consume(&self, delta: Pixels) {
        self.consumed.set(self.consumed.get() + delta);
    }
    pub(crate) fn available(&self, delta: Pixels) -> Pixels {
        (delta - self.consumed.get()).clamp(delta.min(px(0.)), delta.max(px(0.)))
    }
    pub(crate) fn remainder(&self, delta: Pixels, w: &mut Window, cx: &mut App) -> Pixels {
        let rest = (self.split)(self.handle.offset().y, delta, w, cx);
        rest.clamp(delta.min(px(0.)), delta.max(px(0.)))
    }
    /// Route a scroll over a sibling, such as the header, to the same pair.
    pub fn scroll(&self, event: &crate::ScrollEvent, w: &mut Window, cx: &mut App) {
        let delta = event.delta.pixel_delta(w.line_height()).y;
        if delta == px(0.) {
            return;
        }
        let rest = self.remainder(delta, w, cx);
        let pos = self.handle.offset();
        let next = (pos.y + rest).clamp(-self.handle.max_offset().y, px(0.));
        if next != pos.y || rest != delta {
            self.handle.set_offset(point(pos.x, next));
            w.refresh();
            cx.stop_propagation();
        }
    }
}
