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
    /// Attach to the leading edge, with the full safe-area height available to the panel.
    Start,
    /// Attach to the trailing side of the viewport.
    End,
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
    offset: Point<f32>,
    opacity: f32,
    exiting: bool,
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
            offset: Point::default(),
            opacity: 1.,
            exiting: false,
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
    /// Translate the panel by fractions of its own size, fading it
    /// independently of the scrim. A full step clears the safe area too.
    pub fn panel_transform(mut self, offset: Point<f32>, opacity: f32) -> Self {
        self.offset = offset;
        self.opacity = opacity.clamp(0., 1.);
        self
    }
    /// Block repeated keyboard and pointer actions during an exit transition.
    pub fn exiting(mut self, exiting: bool) -> Self {
        self.exiting = exiting;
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
        let progress = window.use_keyed_state((self.id.clone(), "back-progress"), cx, |_, _| 0f32);
        let translation = *progress.read(cx);
        let is_route = matches!(self.placement, ModalPlacement::FullScreen);
        let back = move |e: &crate::BackGestureEvent, w: &mut Window, cx: &mut App| {
            if e.phase == BackGesturePhase::Committed {
                if is_route {
                    progress.update(cx, |p, cx| {
                        *p = 0.;
                        cx.notify()
                    });
                }
                dismiss(w, cx)
            } else if is_route && !w.system_preferences().reduce_motion && !cx.reduce_motion() {
                progress.update(cx, |p, cx| {
                    *p = if e.phase == BackGesturePhase::Progressed {
                        e.progress.clamp(0., 1.)
                    } else {
                        0.
                    };
                    cx.notify()
                });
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
            .opacity(self.opacity)
            .child(self.content);
        let offset = self.offset;
        let panel = |content| {
            super::translate(content, move |bounds| {
                let x = if offset.x < 0. {
                    visible.left()
                } else {
                    viewport.width - visible.right()
                };
                let y = if offset.y < 0. {
                    visible.top()
                } else {
                    viewport.height - visible.bottom()
                };
                crate::point(
                    (bounds.size.width + x) * offset.x,
                    (bounds.size.height + y) * offset.y,
                )
            })
        };
        layer = match self.placement {
            ModalPlacement::FullScreen => layer.child(panel(content.size_full().relative().left(
                viewport.width
                    * if window.system_preferences().right_to_left {
                        -translation
                    } else {
                        translation
                    },
            ))),
            ModalPlacement::Center => layer.child(panel(content)),
            ModalPlacement::Bottom => layer.items_end().child(panel(content)),
            ModalPlacement::BottomEnd => layer.items_end().justify_end().child(panel(content)),
            ModalPlacement::End => layer.justify_end().child(panel(content.h_full())),
            ModalPlacement::Start => layer.justify_start().child(panel(content.h_full())),
            ModalPlacement::At(point) => layer.child(
                anchored()
                    .within_bounds(visible)
                    .position(point)
                    .snap_to_window()
                    .child(panel(content)),
            ),
        };
        if self.exiting {
            layer = layer
                .aria_disabled(true)
                .capture_key_down(|_, w, cx| {
                    w.prevent_default();
                    cx.stop_propagation();
                })
                .child(div().absolute().top_0().left_0().size_full().occlude());
        }
        deferred(
            anchored()
                .position(crate::point(px(0.), px(0.)))
                .child(layer),
        )
        .priority(OVERLAY_PRIORITY)
    }
}

// Cascades are laid out in separate deferred passes. The owning dropdown
// tests outside presses against the complete set of visible panels.
#[derive(Clone, Default)]
struct Cascade(Rc<std::cell::RefCell<Vec<crate::Bounds<Pixels>>>>);
impl PartialEq for Cascade {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// A non-modal surface positioned by its anchor. Construct with [dropdown].
#[derive(crate::IntoElement)]
pub struct Dropdown {
    width: Option<Pixels>,
    above: bool,
    submenu: bool,
    allow_overlap: bool,
    height: Pixels,
    content: AnyElement,
    dismiss: Option<Dismiss>,
}
impl Dropdown {
    /// Use an independent width while tracking the leading edge of the anchor.
    pub fn width(mut self, width: Pixels) -> Self {
        self.width = Some(width);
        self
    }
    /// Place a nested popup beside its parent row. Flip at the window edge
    /// and keep clicks on the submenu inside the parent dismissal region.
    pub fn submenu(mut self, value: bool) -> Self {
        self.submenu = value;
        self
    }
    /// Let the popup overlap its anchor when neither side has room for its
    /// preferred height. Useful for hints attached to large content regions.
    pub fn allow_overlap(mut self, value: bool) -> Self {
        self.allow_overlap = value;
        self
    }
    /// Prefer the area above the anchor when it has enough room.
    pub fn above(mut self, value: bool) -> Self {
        self.above = value;
        self
    }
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
        width: None,
        above: false,
        submenu: false,
        allow_overlap: false,
        height,
        content: content.into_any_element(),
        dismiss: None,
    }
}
impl RenderOnce for Dropdown {
    fn render(self, w: &mut Window, _: &mut App) -> impl IntoElement {
        use crate::{AvailableSpace, Bounds, ContentMask, canvas, point, size};
        let Self {
            width,
            above: prefer_above,
            submenu,
            allow_overlap,
            height,
            content,
            dismiss,
        } = self;
        let parent = w.inherited::<Cascade>().filter(|_| submenu).cloned();
        let root = parent.is_none();
        let cascade = parent.unwrap_or_default();
        let panels = cascade.clone();
        canvas(
            move |anchor, w, cx| {
                if root {
                    panels.0.borrow_mut().clear();
                }
                let visible = w.fully_visible_bounds();
                let clip = visible.intersect(&w.content_mask().bounds);
                if !clip.intersects(&anchor) {
                    return None;
                }
                let above = anchor.top() - visible.top();
                let below = visible.bottom() - anchor.bottom();
                let upwards =
                    (prefer_above && above >= height) || (below < height && above > below);
                let height = height.min(if submenu || allow_overlap {
                    visible.size.height
                } else if upwards {
                    above
                } else {
                    below
                });
                let width = width.unwrap_or(anchor.size.width).min(visible.size.width);
                if height <= px(0.) || width <= px(0.) {
                    return None;
                }
                let rtl = w.system_preferences().right_to_left;
                let x = if submenu {
                    let left = anchor.left() - visible.left();
                    let right = visible.right() - anchor.right();
                    if (rtl && left >= width) || (right < width && left > right) {
                        anchor.left() - width
                    } else {
                        anchor.right()
                    }
                } else if rtl {
                    anchor.right() - width
                } else {
                    anchor.left()
                }
                .clamp(visible.left(), visible.right() - width);
                let y = if submenu {
                    anchor.top()
                } else if upwards {
                    anchor.top() - height
                } else {
                    anchor.bottom()
                }
                .clamp(
                    visible.top(),
                    (visible.bottom() - height).max(visible.top()),
                );
                let mut popup = div()
                    .w(width)
                    .h(height)
                    .occlude()
                    .child(super::scope(panels.clone(), content))
                    .into_any_element();
                popup.layout_as_root(size(width, height).map(AvailableSpace::Definite), w, cx);
                w.defer_draw(
                    popup,
                    point(x, y),
                    OVERLAY_PRIORITY,
                    Some(ContentMask { bounds: visible }),
                );
                let bounds = Bounds::new(point(x, y), size(width, height));
                if !w.is_inert() {
                    panels.0.borrow_mut().push(bounds);
                }
                Some(bounds)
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
                            && !cascade
                                .0
                                .borrow()
                                .iter()
                                .any(|panel| panel.contains(&e.position))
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Context, SystemPreferences, TestAppContext, WindowInsets, size};

    #[crate::test]
    fn modal_edges_follow_layout_direction_inside_the_safe_area(cx: &mut TestAppContext) {
        struct Panel(ModalPlacement);
        impl Render for Panel {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let panel = div().w(px(180.)).bg(crate::red()).when_else(
                    matches!(self.0, ModalPlacement::Start),
                    |el| el.h_full(),
                    |el| el.h(px(100.)),
                );
                Modal::new("panel", "Panel", panel, |_, _| {}).placement(self.0)
            }
        }
        let (panel, cx) = cx.add_window_view(|_, _| Panel(ModalPlacement::Start));
        cx.simulate_resize(size(px(400.), px(600.)));
        cx.platform_window().simulate_insets_change(WindowInsets {
            safe_area: crate::Edges::all(px(10.)),
            ..Default::default()
        });
        for right_to_left in [false, true] {
            cx.platform_window()
                .simulate_preferences_change(SystemPreferences {
                    right_to_left,
                    ..Default::default()
                });
            cx.run_until_parked();
            for placement in [ModalPlacement::Start, ModalPlacement::BottomEnd] {
                cx.update(|w, cx| {
                    assert_eq!(w.system_preferences().right_to_left, right_to_left);
                    panel.update(cx, |panel, cx| {
                        panel.0 = placement;
                        cx.notify();
                    });
                    w.draw(cx).clear(cx);
                    let bounds = w
                        .painted_quads()
                        .into_iter()
                        .find(|q| q.background.solid == crate::red())
                        .expect("visible panel")
                        .bounds;
                    let mut expected = w.fully_visible_bounds();
                    let bottom = matches!(placement, ModalPlacement::BottomEnd);
                    if bottom != right_to_left {
                        expected.origin.x = expected.right() - px(180.);
                    }
                    if bottom {
                        expected.origin.y = expected.bottom() - px(100.);
                        expected.size.height = px(100.);
                    }
                    expected.size.width = px(180.);
                    assert_eq!(bounds, expected.scale(w.scale_factor()));
                });
            }
        }
    }
}
