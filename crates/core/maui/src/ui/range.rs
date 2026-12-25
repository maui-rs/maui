//! Controlled range input. One track can have one or two independently focusable thumbs.
use crate::{
    AccessibleAction, App, Div, ElementId, FocusHandle, HitboxBehavior, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Role, SharedString, Stateful, TouchDragEvent,
    TouchPhase, Window, canvas, div, prelude::*, relative,
};
use std::{cell::Cell, rc::Rc};

/// A finite, ascending scale. A zero step gives continuous pointer input.
#[derive(Clone, Copy, Debug)]
pub struct ValueRange {
    min: f64,
    max: f64,
    step: f64,
}
impl ValueRange {
    /// Create a continuous scale. The endpoints must be finite and strictly increasing.
    pub fn new(min: f64, max: f64) -> Self {
        assert!(
            min < max && (max - min).is_finite(),
            "expected a finite, increasing range"
        );
        Self { min, max, step: 0. }
    }
    /// Snap values to a positive interval relative to the lower endpoint.
    pub fn step(mut self, step: f64) -> Self {
        assert!(
            step > 0. && step.is_finite(),
            "expected a positive finite step"
        );
        self.step = step;
        self
    }
    /// Clamp and snap an incoming value, including both endpoints.
    pub fn normalize(self, value: f64) -> f64 {
        if value.is_nan() || value <= self.min {
            return self.min;
        }
        if value >= self.max {
            return self.max;
        }
        if self.step == 0. {
            return value;
        }
        let snapped = self.min + ((value - self.min) / self.step).round() * self.step;
        if self.max - value < (snapped - value).abs() {
            self.max
        } else {
            snapped.min(self.max)
        }
    }
    /// Convert a value into a fraction of the visual track.
    pub fn fraction(self, value: f64) -> f32 {
        ((self.normalize(value) - self.min) / (self.max - self.min)) as f32
    }
    fn increment(self) -> f64 {
        if self.step == 0. {
            (self.max - self.min) / 100.
        } else {
            self.step
        }
    }
    /// Move by whole steps, including a final interval shorter than the step.
    /// Continuous scales use one percent of the range for each step.
    pub fn step_by(self, value: f64, steps: i32) -> f64 {
        self.shifted(self.normalize(value), f64::from(steps))
    }
    fn shifted(self, value: f64, delta: f64) -> f64 {
        // The last interval can be shorter than a step.
        if delta < 0. && self.step > 0. && value == self.max {
            // A decimal scale such as 0..=0.07 by 0.01 can divide to
            // 7.000000000000001. Do not invent an extra stop at the end.
            let count = (self.max - self.min) / self.step;
            let last = if (count - count.round()).abs() <= count * (2. * f64::EPSILON) {
                count.round()
            } else {
                count.ceil()
            };
            return self.normalize(self.min + (last + delta) * self.step);
        }
        self.normalize(value + delta * self.increment())
    }
}

type Change = Rc<dyn Fn(f64, Option<f64>, &mut Window, &mut App)>;

type Projection = Box<dyn Fn(crate::Bounds<crate::Pixels>, crate::Point<crate::Pixels>) -> f64>;
type Release = Rc<dyn Fn(&mut Window, &mut App)>;

/// A single or double ended range. Values are controlled by the caller.
pub struct RangeControl {
    id: ElementId,
    label: SharedString,
    range: ValueRange,
    start: f64,
    end: Option<f64>,
    disabled: bool,
    change: Change,
    axis: crate::Axis,
    projection: Option<Projection>,
    begin: Option<Release>,
    format: Option<Rc<dyn Fn(f64) -> SharedString>>,
    release: Option<Release>,
    motion: Option<crate::SpringConfig>,
}

impl RangeControl {
    /// Called once when a pointer or touch drag captures a thumb.
    pub fn on_drag_start(mut self, begin: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.begin = Some(Rc::new(begin));
        self
    }
    /// Provide a human-readable value while preserving the numeric accessibility range.
    pub fn value_format(mut self, format: impl Fn(f64) -> SharedString + 'static) -> Self {
        self.format = Some(Rc::new(format));
        self
    }
    /// Bind the first thumb. Use [Self::end] for interval selection.
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        range: ValueRange,
        value: f64,
        change: impl Fn(f64, Option<f64>, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            range,
            start: range.normalize(value),
            end: None,
            axis: crate::Axis::Horizontal,
            disabled: false,
            projection: None,
            begin: None,
            format: None,
            release: None,
            motion: None,
            change: Rc::new(change),
        }
    }
    /// Set the direction of a linear slider. Vertical tracks increase upwards.
    /// Touch gestures perpendicular to the track are available to scroll views.
    pub fn axis(mut self, axis: crate::Axis) -> Self {
        self.axis = axis;
        self
    }
    /// Map a pointer in window coordinates to an absolute value, e.g. for a
    /// rotary control. Custom projections own drags along both axes. The thumb
    /// builder must position the accessible target within the track.
    pub fn value_at(
        mut self,
        projection: impl Fn(crate::Bounds<crate::Pixels>, crate::Point<crate::Pixels>) -> f64 + 'static,
    ) -> Self {
        self.projection = Some(Box::new(projection));
        self
    }
    /// Run after a completed pointer interaction, excluding cancelled touches.
    pub fn on_release(mut self, release: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.release = Some(Rc::new(release));
        self
    }
    /// Bind the upper thumb. Thumbs cannot cross.
    pub fn end(mut self, value: f64) -> Self {
        self.end = Some(self.range.normalize(value).max(self.start));
        self
    }
    /// Disable pointer, keyboard and accessibility changes.
    pub fn disabled(mut self, value: bool) -> Self {
        self.disabled = value;
        self
    }

    /// Whether interaction is disabled.
    pub fn is_disabled(&self) -> bool {
        self.disabled
    }

    /// Animate keyboard, accessibility and controlled value changes.
    /// Direct manipulation always follows the pointer without interpolation.
    pub fn motion(mut self, motion: Option<crate::SpringConfig>) -> Self {
        self.motion = motion;
        self
    }

    /// Render custom track and thumb visuals. Both fractions are in [0, 1].
    pub fn render_with(
        self,
        window: &mut Window,
        cx: &mut App,
        track: impl FnOnce(f32, Option<f32>) -> crate::AnyElement,
        thumb: impl Fn(Stateful<Div>) -> Stateful<Div>,
    ) -> Stateful<Div> {
        let Self {
            id,
            label,
            range,
            start,
            end,
            disabled,
            change,
            axis,
            projection,
            begin: started,
            format,
            release,
            motion,
        } = self;
        let custom = projection.is_some();
        let vertical = axis == crate::Axis::Vertical;
        let rtl = !vertical && window.system_preferences().right_to_left;
        let drag = window
            .use_keyed_state((id.clone(), "drag"), cx, |_, _| {
                Rc::new(Cell::new(None::<bool>))
            })
            .read(cx)
            .clone();
        if disabled {
            drag.set(None);
        }
        let mut display = |key: &'static str, value| {
            let target = range.fraction(value);
            super::spring_value(
                (id.clone(), key),
                target,
                motion.filter(|_| drag.get().is_none()),
                window,
                cx,
            )
            .clamp(0., 1.)
        };
        let low = display("start", start);
        let high = end.map(|value| display("end", value).max(low));
        let mut el = div()
            .id(id.clone())
            .relative()
            .flex()
            .items_center()
            .child(track(low, high));
        let set = Rc::new(move |upper: bool, v: f64, w: &mut Window, cx: &mut App| {
            let v = range.normalize(v);
            let next = if upper {
                (start, Some(v.max(start)))
            } else {
                (v.min(end.unwrap_or(range.max)), end)
            };
            if next != (start, end) {
                change(next.0, next.1, w, cx)
            }
        });
        let mut handles = smallvec::SmallVec::<[FocusHandle; 2]>::new();
        for (i, value) in [Some(start), end].into_iter().flatten().enumerate() {
            let upper = i == 1;
            let title = if end.is_none() {
                label.clone()
            } else {
                format!("{} {}", label, i + 1).into()
            };
            let fraction = if upper { high.unwrap_or(low) } else { low };
            let mut target = div()
                .id(("thumb", i))
                .absolute()
                .when(!custom, |el| {
                    if vertical {
                        el.top(relative(1. - fraction))
                    } else {
                        el.left(relative(if rtl { 1. - fraction } else { fraction }))
                    }
                })
                .control_style(true)
                .role(Role::Slider)
                .when(!custom, |el| {
                    el.aria_orientation(if vertical {
                        accesskit::Orientation::Vertical
                    } else {
                        accesskit::Orientation::Horizontal
                    })
                })
                .aria_label(title)
                .aria_disabled(disabled)
                .aria_numeric_value(value)
                .when_some(format.as_ref(), |el, format| el.aria_value(format(value)))
                .aria_numeric_value_step(range.increment())
                .aria_min_numeric_value(if upper { start } else { range.min })
                .aria_max_numeric_value(if upper {
                    range.max
                } else {
                    end.unwrap_or(range.max)
                });
            if !disabled {
                let focus = window.with_id(id.clone(), |w| {
                    w.use_keyed_state(("thumb-focus", i), cx, |_, cx| {
                        cx.focus_handle().tab_stop(true)
                    })
                    .read(cx)
                    .clone()
                });
                target = target.track_focus(&focus);
                handles.push(focus);
                let update = set.clone();
                target = target.on_key_down(move |e, w, cx| {
                    if e.keystroke.modifiers.modified() {
                        return;
                    }
                    let v = match e.keystroke.key.as_str() {
                        "right" if rtl => range.shifted(value, -1.),
                        "left" if rtl => range.shifted(value, 1.),
                        "right" | "up" => range.shifted(value, 1.),
                        "left" | "down" => range.shifted(value, -1.),
                        "pageup" => range.shifted(value, 10.),
                        "pagedown" => range.shifted(value, -10.),
                        "home" => range.min,
                        "end" => range.max,
                        _ => return,
                    };
                    w.prevent_default();
                    cx.stop_propagation();
                    update(upper, v, w, cx);
                });
                for (act, delta) in [
                    (AccessibleAction::Increment, 1.),
                    (AccessibleAction::Decrement, -1.),
                ] {
                    let update = set.clone();
                    target = target.on_a11y_action(act, move |_, w, cx| {
                        update(upper, range.shifted(value, delta), w, cx)
                    });
                }
                let update = set.clone();
                target = target.on_a11y_action(AccessibleAction::SetValue, move |data, w, cx| {
                    if let Some(crate::accesskit::ActionData::NumericValue(v)) = data {
                        update(upper, *v, w, cx);
                    }
                });
            }
            el = el.child(thumb(target));
        }
        if disabled {
            return el;
        }
        el.cursor_pointer().child(
            canvas(
                |bounds, w, _| w.insert_hitbox(bounds, HitboxBehavior::Normal),
                move |bounds, hit, w, _| {
                    let active = drag.clone();
                    let input = Rc::new(
                        move |position: crate::Point<crate::Pixels>,
                              begin: Option<crate::Point<crate::Pixels>>,
                              w: &mut Window,
                              cx: &mut App| {
                            let span = if vertical {
                                bounds.size.height
                            } else {
                                bounds.size.width
                            };
                            if span <= crate::px(0.) {
                                return;
                            }
                            let at = |pt: crate::Point<crate::Pixels>| {
                                if let Some(project) = &projection {
                                    return range.normalize(project(bounds, pt));
                                }
                                let offset = if vertical {
                                    bounds.bottom() - pt.y
                                } else {
                                    pt.x - bounds.left()
                                };
                                let t = (offset / span).clamp(0., 1.);
                                range.min
                                    + f64::from(if rtl { 1. - t } else { t })
                                        * (range.max - range.min)
                            };
                            if let Some(origin) = begin {
                                let t = range.fraction(at(origin));
                                let upper = high
                                    .is_some_and(|h| t > (h + low) / 2. || (low == h && t >= h));
                                if active.replace(Some(upper)).is_none()
                                    && let Some(start) = &started
                                {
                                    start(w, cx);
                                }
                                handles[usize::from(upper)].focus(w, cx);
                            }
                            if let Some(upper) = active.get() {
                                w.prevent_default();
                                cx.stop_propagation();
                                set(upper, at(position), w, cx);
                            }
                        },
                    );
                    let down = input.clone();
                    let touch_hit = hit.clone();
                    w.on_mouse_event(move |e: &MouseDownEvent, phase, w, cx| {
                        if phase.bubble() && e.button == MouseButton::Left && hit.is_hovered(w) {
                            down(e.position, Some(e.position), w, cx)
                        }
                    });
                    let moved = input.clone();
                    let mouse = drag.clone();
                    w.on_mouse_event(move |e: &MouseMoveEvent, phase, w, cx| {
                        if phase.capture() && mouse.get().is_some() {
                            if e.dragging() {
                                moved(e.position, None, w, cx)
                            } else {
                                mouse.set(None)
                            }
                        }
                    });
                    let up = drag.clone();
                    let released = release.clone();
                    w.on_mouse_event(move |e: &MouseUpEvent, phase, w, cx| {
                        if phase.capture()
                            && e.button == MouseButton::Left
                            && up.take().is_some()
                            && let Some(done) = &released
                        {
                            done(w, cx)
                        }
                    });
                    w.on_mouse_event(move |e: &TouchDragEvent, phase, w, cx| {
                        if !phase.bubble() {
                            return;
                        }
                        match e.phase {
                            TouchPhase::Started
                                if bounds.contains(&e.start_position)
                                    && touch_hit.is_hovered(w) =>
                            {
                                if custom {
                                    input(e.position, Some(e.start_position), w, cx);
                                } else {
                                    drag.set(None);
                                    w.claim_touch_drag_on_axis(axis);
                                }
                                cx.stop_propagation();
                            }
                            TouchPhase::Moved => {
                                if drag.get().is_some() {
                                    input(e.position, None, w, cx)
                                } else if bounds.contains(&e.start_position)
                                    && touch_hit.is_hovered(w)
                                {
                                    input(e.position, Some(e.start_position), w, cx)
                                }
                            }
                            TouchPhase::Ended if drag.take().is_some() => {
                                if let Some(done) = &release {
                                    done(w, cx);
                                }
                            }
                            TouchPhase::Started => {}
                            _ => drag.set(None),
                        }
                    });
                },
            )
            .absolute()
            .size_full(),
        )
    }
}
