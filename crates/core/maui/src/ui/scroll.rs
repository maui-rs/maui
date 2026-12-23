//! Scrollbar gestures shared by ordinary and virtualized viewports.
use crate::{
    App, Bounds, ElementId, HitboxBehavior, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, ScrollHandle, TouchDragEvent, TouchPhase, Window, canvas, point,
    prelude::*, px, size,
};
use std::{cell::Cell, rc::Rc};

type Paint = Box<dyn FnOnce(Bounds<Pixels>, &mut Window, &mut App)>;

/// A vertical scrollbar overlay. The parent supplies the same scroll handle
/// as its viewport, and paints a thumb inside the provided hit target.
#[derive(crate::IntoElement)]
pub struct Scrollbar {
    id: ElementId,
    handle: ScrollHandle,
    width: Pixels,
    minimum: Pixels,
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
            paint: Box::new(paint),
        }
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
        let drag = window
            .use_keyed_state((self.id, "scroll-drag"), cx, |_, _| {
                Rc::new(Cell::new(None::<Pixels>))
            })
            .read(cx)
            .clone();
        let handle = self.handle;
        canvas(
            |bounds, w, _| w.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |b, hit, w, cx| {
                let h = b.size.height;
                let max = handle.max_offset().y;
                if h <= px(1.) || max <= px(0.) {
                    drag.set(None);
                    return;
                }
                let length = (h * (h / (h + max))).max(self.minimum).min(h - px(1.));
                let travel = h - length;
                let offset = travel * (-handle.offset().y / max).clamp(0., 1.);
                let rect =
                    Bounds::new(b.origin + point(px(0.), offset), size(b.size.width, length));
                (self.paint)(rect, w, cx);
                let owner = w.current_view();
                let active = drag.clone();
                let move_to = Rc::new(
                    move |y: Pixels, begin: Option<Pixels>, w: &mut Window, cx: &mut App| {
                        if let Some(origin) = begin {
                            let grab = if (rect.top()..=rect.bottom()).contains(&origin) {
                                origin - rect.top()
                            } else {
                                length / 2.
                            };
                            active.set(Some(grab));
                        }
                        if let Some(grab) = active.get() {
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
                let moving = drag.clone();
                let on_move = move_to.clone();
                w.on_mouse_event(move |ev: &MouseMoveEvent, phase, w, cx| {
                    if phase.capture() && moving.get().is_some() {
                        if ev.dragging() {
                            on_move(ev.position.y, None, w, cx);
                        } else {
                            moving.set(None);
                        }
                    }
                });
                let up = drag.clone();
                w.on_mouse_event(move |ev: &MouseUpEvent, phase, _, _| {
                    if phase.capture() && ev.button == MouseButton::Left {
                        up.set(None);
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
                        TouchPhase::Ended | TouchPhase::Cancelled => drag.set(None),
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
