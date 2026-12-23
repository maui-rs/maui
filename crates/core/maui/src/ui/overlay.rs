//! Transient UI whose keyboard and pointer interaction is isolated from the owning view.
use crate::{
    AnyElement, App, BackGesturePhase, ElementId, Hsla, MouseButton, Pixels, Point, Role,
    SharedString, Window, anchored, deferred, div, prelude::*, px, transparent_black,
};
use std::rc::Rc;

// A popup inside a modal is discovered in a later prepaint round. Keeping
// the same priority ensures nested overlays are drawn above their owners.
pub(super) const OVERLAY_PRIORITY: usize = 10;

/// Where to position the content inside the viewport.
#[derive(Clone, Copy, Default)]
pub enum ModalPlacement {
    /// Center the content in both axes.
    #[default]
    Center,
    /// Cover the viewport. Content manages its own safe area and keyboard insets.
    FullScreen,
    /// Attach to the lower edge.
    Bottom,
    /// Align content to the trailing bottom corner inside the safe area.
    BottomEnd,
    /// Attach to the leading edge.
    Start,
    /// Fit a popup at a window coordinate.
    At(Point<Pixels>),
}

type Dismiss = Rc<dyn Fn(&mut Window, &mut App)>;

/// Render while open. Removing the element releases its scope and restores focus.
#[derive(crate::IntoElement)]
pub struct Modal {
    id: ElementId,
    label: SharedString,
    role: Role,
    placement: ModalPlacement,
    scrim: Hsla,
    content: AnyElement,
    dismiss: Dismiss,
    dismiss_outside: bool,
}
impl Modal {
    /// The dismiss handler should remove this modal from the next render.
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        content: impl IntoElement,
        dismiss: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            role: Role::Dialog,
            content: content.into_any_element(),
            placement: ModalPlacement::Center,
            scrim: transparent_black(),
            dismiss: Rc::new(dismiss),
            dismiss_outside: true,
        }
    }
    /// Set the modal surface's accessible role.
    pub fn role(mut self, role: Role) -> Self {
        self.role = role;
        self
    }
    /// Override the transparent backdrop.
    pub fn scrim(mut self, color: impl Into<Hsla>) -> Self {
        self.scrim = color.into();
        self
    }
    /// Choose where to present the content.
    pub fn placement(mut self, placement: ModalPlacement) -> Self {
        self.placement = placement;
        self
    }
    /// Allow or prevent dismissing by pressing the backdrop.
    pub fn dismiss_outside(mut self, enabled: bool) -> Self {
        self.dismiss_outside = enabled;
        self
    }
}

impl RenderOnce for Modal {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let root = window.use_keyed_state((self.id.clone(), "modal-focus"), cx, |_, cx| {
            cx.focus_handle().tab_stop(false)
        });
        let root = root.read(cx).clone();
        let backdrop = self.dismiss.clone();
        let escape = self.dismiss.clone();
        let dismiss = self.dismiss;
        let back = move |e: &crate::BackGestureEvent, w: &mut Window, cx: &mut App| {
            if e.phase == BackGesturePhase::Committed {
                dismiss(w, cx)
            }
        };
        let viewport = window.viewport_size();
        let visible = if matches!(self.placement, ModalPlacement::FullScreen) {
            crate::Bounds::new(crate::Point::default(), viewport)
        } else {
            window.fully_visible_bounds()
        };
        let mut layer = div()
            .id(self.id)
            .role(self.role)
            .aria_label(self.label)
            .modal_scope(&root)
            .w(viewport.width)
            .h(viewport.height)
            .pt(visible.top())
            .pl(visible.left())
            .pr((viewport.width - visible.right()).max(px(0.)))
            .pb((viewport.height - visible.bottom()).max(px(0.)))
            .flex()
            .items_center()
            .justify_center()
            .on_key_down(move |e, w, cx| {
                if e.keystroke.key == "escape" && !w.default_prevented() {
                    w.prevent_default();
                    cx.stop_propagation();
                    escape(w, cx);
                }
            })
            .child(
                div()
                    .id("backdrop")
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .bg(self.scrim)
                    .occlude()
                    .on_back_gesture(back.clone())
                    .on_mouse_down(MouseButton::Left, |_, w, cx| {
                        w.prevent_default();
                        cx.stop_propagation()
                    })
                    .on_click(move |_, w, cx| {
                        cx.stop_propagation();
                        if self.dismiss_outside {
                            backdrop(w, cx)
                        }
                    }),
            );
        let content = div()
            .occlude()
            .on_back_gesture(back)
            .max_w(visible.size.width)
            .max_h(visible.size.height)
            .child(self.content);
        layer = match self.placement {
            ModalPlacement::FullScreen => layer.child(content.size_full()),
            ModalPlacement::Center => layer.child(content),
            ModalPlacement::Bottom => layer.items_end().child(content),
            ModalPlacement::BottomEnd => layer
                .items_end()
                .when(window.system_preferences().right_to_left, |el| {
                    el.justify_start()
                })
                .when(!window.system_preferences().right_to_left, |el| {
                    el.justify_end()
                })
                .child(content),
            ModalPlacement::Start => layer.justify_start().child(content),
            ModalPlacement::At(point) => layer.child(
                anchored()
                    .within_bounds(visible)
                    .position(point)
                    .snap_to_window()
                    .child(content),
            ),
        };
        deferred(
            anchored()
                .position(crate::point(px(0.), px(0.)))
                .child(layer),
        )
        .priority(OVERLAY_PRIORITY)
    }
}

/// A non-modal surface positioned by its anchor. Construct with [dropdown].
#[derive(crate::IntoElement)]
pub struct Dropdown {
    height: Pixels,
    content: AnyElement,
    dismiss: Option<Dismiss>,
}
impl Dropdown {
    /// Dismiss on an outside press or system back. A press outside the popup
    /// continues to its intended target, including another input.
    pub fn on_dismiss(mut self, dismiss: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.dismiss = Some(Rc::new(dismiss));
        self
    }
}

/// Attach a non-modal popup to a relatively positioned parent. Layout uses
/// the anchor's current frame, even when a scroll or keyboard moves the view.
/// The popup matches the anchor's width and chooses the side with enough room.
/// Pass a scrollable child to allow heights below the requested ideal height.
pub fn dropdown(height: Pixels, content: impl IntoElement) -> Dropdown {
    Dropdown {
        height,
        content: content.into_any_element(),
        dismiss: None,
    }
}
impl RenderOnce for Dropdown {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        use crate::{AvailableSpace, Bounds, ContentMask, canvas, point, size};
        let Self {
            height,
            content,
            dismiss,
        } = self;
        canvas(
            move |anchor, w, cx| {
                let visible = w.fully_visible_bounds();
                let clip = visible.intersect(&w.content_mask().bounds);
                if !clip.intersects(&anchor) {
                    return None;
                }
                let above = anchor.top() - visible.top();
                let below = visible.bottom() - anchor.bottom();
                let upwards = below < height && above > below;
                let height = height.min(if upwards { above } else { below });
                let width = anchor.size.width.min(visible.size.width);
                if height <= px(0.) || width <= px(0.) {
                    return None;
                }
                let x = anchor.left().clamp(visible.left(), visible.right() - width);
                let y = if upwards {
                    anchor.top() - height
                } else {
                    anchor.bottom()
                };
                let mut popup = div()
                    .w(width)
                    .h(height)
                    .occlude()
                    .child(content)
                    .into_any_element();
                popup.layout_as_root(size(width, height).map(AvailableSpace::Definite), w, cx);
                w.defer_draw(
                    popup,
                    point(x, y),
                    OVERLAY_PRIORITY,
                    Some(ContentMask { bounds: visible }),
                );
                Some(Bounds::new(point(x, y), size(width, height)))
            },
            move |anchor, popup, w, _| {
                if let (Some(popup), Some(dismiss)) = (popup, dismiss) {
                    // Claim system back only while the popup is visible. Its owner
                    // keeps focus and can still navigate to the next field.
                    w.register_overlay(None);
                    let outside = dismiss.clone();
                    w.on_mouse_event(move |e: &crate::MouseDownEvent, phase, w, cx| {
                        if phase.capture()
                            && !anchor.contains(&e.position)
                            && !popup.contains(&e.position)
                        {
                            outside(w, cx);
                        }
                    });
                    w.on_mouse_event(move |e: &crate::BackGestureEvent, phase, w, cx| {
                        if phase.bubble() {
                            w.prevent_default();
                            cx.stop_propagation();
                            if e.phase == BackGesturePhase::Committed {
                                dismiss(w, cx)
                            }
                        }
                    });
                }
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }
}
