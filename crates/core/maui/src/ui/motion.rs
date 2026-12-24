use crate::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, Pixels, Point, SpringConfig, SpringState, Window,
};
use maui_scheduler::Instant;

/// A retargetable spring. Keep this in gesture state to hand the current
/// position and velocity directly from a drag to an animation.
#[derive(Clone, Copy, Debug)]
pub struct SpringTrack {
    value: SpringState,
    last: Option<(Instant, f32, SpringConfig)>,
}

impl SpringTrack {
    /// Start at rest.
    pub fn new(position: f32) -> Self {
        Self {
            value: SpringState {
                position,
                velocity: 0.,
            },
            last: None,
        }
    }

    /// Take control of a moving spring, in units and units per second.
    pub fn set(&mut self, position: f32, velocity: f32) {
        self.value = SpringState { position, velocity };
        self.last = None;
    }

    /// Last displayed position and velocity.
    pub fn state(&self) -> SpringState {
        self.value
    }

    /// Advance along the previous trajectory before applying a new goal.
    /// Requests frames while moving. Disabled motion also clears old velocity.
    pub fn sample(
        &mut self,
        target: f32,
        spring: Option<SpringConfig>,
        w: &Window,
        cx: &App,
    ) -> f32 {
        let Some(config) =
            spring.filter(|_| !cx.reduce_motion() && !w.system_preferences().reduce_motion)
        else {
            self.set(target, 0.);
            return target;
        };
        let now = cx.background_executor().now();
        if let Some((time, goal, old)) = self.last {
            let dt = now.saturating_duration_since(time).as_secs_f32();
            self.value = old.step(self.value, goal, dt);
        }
        if config.is_settled(self.value, target, 0.001) {
            self.set(target, 0.);
        } else {
            self.last = Some((now, target, config));
            w.request_animation_frame();
        }
        self.value.position
    }
}

/// Sample a spring during render for values shared by multiple elements or
/// layout properties. A new track starts at its target. Use a distinct key
/// per track and pass `None` to snap (also automatic for reduced motion).
pub fn spring_value(
    key: impl Into<ElementId>,
    target: f32,
    spring: Option<SpringConfig>,
    window: &mut Window,
    cx: &App,
) -> f32 {
    spring_value_from(key, target, target, spring, window, cx)
}

/// Like [spring_value], with an explicit initial position on first mount.
pub fn spring_value_from(
    key: impl Into<ElementId>,
    from: f32,
    target: f32,
    spring: Option<SpringConfig>,
    window: &mut Window,
    cx: &App,
) -> f32 {
    window.with_global_id(key.into(), |id, w| {
        w.with_element_state_mut(id, |slot, w| {
            slot.get_or_insert_with(|| SpringTrack::new(from))
                .sample(target, spring, w, cx)
        })
    })
}

/// Move a subtree by an offset computed from its laid-out bounds. Layout
/// stays fixed while paint, hit testing and accessibility move together.
pub fn translate(
    child: impl IntoElement,
    offset: impl Fn(Bounds<Pixels>) -> Point<Pixels> + 'static,
) -> Translation {
    Translation {
        child: child.into_any_element(),
        offset: Box::new(offset),
    }
}

/// A layout-transparent translation created by [translate].
pub struct Translation {
    child: AnyElement,
    offset: Box<dyn Fn(Bounds<Pixels>) -> Point<Pixels>>,
}

impl Element for Translation {
    type RequestLayoutState = ();
    type PrepaintState = ();
    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }
    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        w: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(w, cx), ())
    }
    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        w: &mut Window,
        cx: &mut App,
    ) {
        w.with_element_offset((self.offset)(bounds), |w| self.child.prepaint(w, cx));
    }
    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        w: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(w, cx);
    }
}

/// Reveal a child's natural extent along one axis without scaling its contents.
/// Keep the child mounted while the fraction is changing. At 1 it participates
/// in normal layout, so content and viewport changes update the measured size.
pub fn reveal(
    id: impl Into<ElementId>,
    axis: crate::Axis,
    fraction: f32,
    child: impl IntoElement,
    w: &mut Window,
    cx: &mut App,
) -> crate::Div {
    use crate::{div, prelude::*, px};
    use std::{cell::Cell, rc::Rc};
    let extent = w
        .use_keyed_state((id.into(), "reveal-extent"), cx, |_, _| {
            Rc::new(Cell::new(px(0.)))
        })
        .read(cx)
        .clone();
    let vertical = axis == crate::Axis::Vertical;
    let visible = extent.get() * fraction.clamp(0., 1.);
    div()
        .flex()
        .flex_none()
        .when(vertical, |el| el.flex_col().w_full())
        .when(fraction < 1., |el| {
            el.overflow_hidden()
                .when_else(vertical, |el| el.h(visible), |el| el.w(visible))
        })
        .on_children_prepainted(move |bounds, w, _| {
            if let Some(bounds) = bounds.first() {
                let natural = if vertical {
                    bounds.size.height
                } else {
                    bounds.size.width
                };
                if extent.replace(natural) != natural && fraction > 0. && fraction < 1. {
                    w.request_animation_frame();
                }
            }
        })
        .child(
            div()
                .flex_none()
                .when(vertical, |el| el.w_full())
                .child(child),
        )
}
