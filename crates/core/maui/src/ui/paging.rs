//! Captured drags and virtual, weighted paging shared by design systems.
use crate::{
    App, Axis, Bounds, DragConstraint, ElementId, HitboxBehavior, Instant, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, SpringConfig, SpringState,
    TouchDragEvent, TouchPhase, Window, canvas, div, prelude::*, relative,
};
use std::{cell::Cell, rc::Rc};

/// A transparent input layer. Place it before the content so child controls
/// get first refusal. The start callback chooses the accepted axis/direction.
pub fn drag_region(
    id: impl Into<ElementId>,
    w: &mut Window,
    cx: &mut App,
    start: impl Fn(Bounds<Pixels>, Point<Pixels>) -> Option<DragConstraint> + 'static,
    drag: impl Fn(&TouchDragEvent, Bounds<Pixels>, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    #[derive(Default)]
    struct Capture {
        touch: Cell<bool>,
        mouse: Cell<Option<(Point<Pixels>, DragConstraint)>>,
        dragging: Cell<bool>,
    }
    let state = w
        .use_keyed_state((id.into(), "capture"), cx, |_, _| {
            Rc::new(Capture::default())
        })
        .read(cx)
        .clone();
    canvas(
        |b, w, _| w.insert_hitbox(b, HitboxBehavior::Normal),
        move |b, hit, w, _| {
            let start = Rc::new(start);
            let drag = Rc::new(drag);
            let (s, begin, update) = (state.clone(), start.clone(), drag.clone());
            let area = hit.clone();
            w.on_mouse_event(move |e: &TouchDragEvent, phase, w, cx| {
                if phase.capture() {
                    if e.phase == TouchPhase::Started {
                        s.touch.set(false)
                    }
                    return;
                }
                if e.phase == TouchPhase::Started {
                    if area.is_hovered(w)
                        && b.contains(&e.start_position)
                        && let Some(constraint) = begin(b, e.start_position)
                    {
                        match constraint {
                            DragConstraint::Axis(a) => w.claim_touch_drag_on_axis(a),
                            DragConstraint::Direction(d) => w.claim_touch_drag_in_direction(d),
                        }
                        s.touch.set(true);
                        cx.stop_propagation()
                    }
                } else if s.touch.get() {
                    if e.phase != TouchPhase::Moved {
                        s.touch.set(false)
                    }
                    update(e, b, w, cx);
                    cx.stop_propagation()
                }
            });
            let s = state.clone();
            let area = hit;
            w.on_mouse_event(move |e: &MouseDownEvent, phase, w, _| {
                if e.button != MouseButton::Left {
                    return;
                }
                if phase.capture() {
                    s.mouse.set(None);
                    s.dragging.set(false);
                    return;
                }
                if area.is_hovered(w)
                    && b.contains(&e.position)
                    && let Some(constraint) = start(b, e.position)
                {
                    s.mouse.set(Some((e.position, constraint)));
                }
            });
            let s = state.clone();
            let update = drag.clone();
            w.on_mouse_event(move |e: &MouseMoveEvent, phase, w, cx| {
                if phase.capture()
                    && let Some((origin, constraint)) = s.mouse.get()
                {
                    if !s.dragging.get() {
                        let delta = e.position - origin;
                        if !e.dragging() || delta.magnitude() < 3. {
                            return;
                        }
                        if !constraint.accepts(delta) {
                            s.mouse.set(None);
                            return;
                        }
                        s.dragging.set(true);
                    }
                    if !e.dragging() {
                        s.mouse.set(None);
                        s.dragging.set(false);
                    }
                    update(
                        &TouchDragEvent {
                            phase: if e.dragging() {
                                TouchPhase::Moved
                            } else {
                                TouchPhase::Cancelled
                            },
                            start_position: origin,
                            position: e.position,
                        },
                        b,
                        w,
                        cx,
                    )
                }
            });
            w.on_mouse_event(move |e: &MouseUpEvent, phase, w, cx| {
                if phase.capture()
                    && e.button == MouseButton::Left
                    && let Some((origin, _)) = state.mouse.take()
                    && state.dragging.replace(false)
                {
                    drag(
                        &TouchDragEvent {
                            phase: TouchPhase::Ended,
                            start_position: origin,
                            position: e.position,
                        },
                        b,
                        w,
                        cx,
                    )
                }
            });
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// Velocity in logical units per second. Ignore very short samples,
/// and drop the old velocity when the pointer pauses.
#[derive(Default, Debug)]
pub struct DragVelocity {
    last: Option<(Instant, f32)>,
    velocity: f32,
}
impl DragVelocity {
    /// Update a drag at the platform clock.
    pub fn sample(&mut self, now: Instant, value: f32) -> f32 {
        if let Some((then, previous)) = self.last {
            let dt = now.saturating_duration_since(then).as_secs_f32();
            if dt < 0.004 {
                return self.velocity;
            }
            if dt > 0.12 {
                self.velocity = 0.
            } else if value != previous {
                self.velocity = (value - previous) / dt;
            }
        }
        self.last = Some((now, value));
        self.velocity
    }
}
struct Position {
    // Keep all floating-point arithmetic local to the controlled index.
    // Adjacent indices are indistinguishable as f32 on very large lists.
    index: usize,
    value: SpringState,
    updated: Instant,
    anchor: Option<f32>,
    velocity: DragVelocity,
}

type PageObserver = Rc<dyn Fn(usize, f32, &mut App)>;
/// A shared position sampled by page indicators during paint.
#[derive(Clone, Default)]
pub struct PageProgress {
    position: Rc<Cell<Option<(usize, f32)>>>,
    observer: Option<PageObserver>,
    jump: Rc<Cell<bool>>,
}
impl PageProgress {
    /// The controlled page and signed fractional displacement, kept separate
    /// to avoid losing precision on large lists.
    pub fn position(&self) -> Option<(usize, f32)> {
        self.position.get()
    }
    /// Observe changes after layout. Unchanged frames do not notify the listener.
    pub fn on_progress(mut self, f: impl Fn(usize, f32, &mut App) + 'static) -> Self {
        self.observer = Some(Rc::new(f));
        self
    }
    /// Settle the next render at the controlled destination immediately.
    pub fn jump(&self) {
        self.jump.set(true);
    }
}
/// A controlled paging surface. Weights describe the fractions visible at rest.
/// Only visible items and incoming items during a drag are constructed.
#[derive(crate::IntoElement)]
pub struct PageView {
    id: ElementId,
    count: usize,
    index: usize,
    widths: Vec<f32>,
    axis: Axis,
    reverse: bool,
    threshold: f32,
    progress: Option<PageProgress>,
    allowed: Option<Rc<dyn Fn(usize) -> bool>>,
    motion: Option<SpringConfig>,
    render: Box<dyn FnMut(usize, &mut Window, &mut App) -> crate::AnyElement>,
    change: Rc<dyn Fn(usize, &mut Window, &mut App)>,
}
impl PageView {
    /// Build pages on demand, reporting the snapped index when a drag ends.
    pub fn new<E: IntoElement>(
        id: impl Into<ElementId>,
        count: usize,
        index: usize,
        mut build: impl FnMut(usize, &mut Window, &mut App) -> E + 'static,
        change: impl Fn(usize, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            count,
            index: index.min(count.saturating_sub(1)),
            widths: vec![1.],
            axis: Axis::Horizontal,
            reverse: false,
            threshold: 0.28,
            progress: None,
            allowed: None,
            motion: Some(SpringConfig::new(320., 34., 1.)),
            render: Box::new(move |i, w, cx| build(i, w, cx).into_any_element()),
            change: Rc::new(change),
        }
    }
    /// Configure the visible slots. A sum above one leaves the last item partially visible.
    pub fn widths(mut self, widths: &[f32]) -> Self {
        assert!(!widths.is_empty() && widths.iter().all(|v| v.is_finite() && *v > 0.));
        self.widths = widths.to_vec();
        self
    }

    /// Divide the viewport into proportional slots, starting with the active page.
    /// Each weight must be positive. Short lists use only the relevant prefix.
    pub fn weights(mut self, weights: impl AsRef<[u32]>) -> Self {
        let weights = weights.as_ref();
        assert!(
            !weights.is_empty() && !weights.contains(&0),
            "expected positive page weights"
        );
        let total = weights.iter().map(|&w| f64::from(w)).sum::<f64>();
        self.widths = weights
            .iter()
            .map(|&w| (f64::from(w) / total) as f32)
            .collect();
        self
    }
    /// Read the latest destination from a controller at render time.
    pub fn index(mut self, index: usize) -> Self {
        self.index = index.min(self.count.saturating_sub(1));
        self
    }

    /// Configure the paging axis.
    pub fn axis(mut self, axis: Axis) -> Self {
        self.axis = axis;
        self
    }
    /// Reverse physical movement, independently of reading direction.
    pub fn reverse(mut self, value: bool) -> Self {
        self.reverse = value;
        self
    }
    /// Fraction of one slot needed to commit a slow swipe.
    pub fn snap_threshold(mut self, value: f32) -> Self {
        self.threshold = value.clamp(0., 1.);
        self
    }
    /// Share live position with a tab strip or another indicator.
    pub fn progress(mut self, progress: &PageProgress) -> Self {
        self.progress = Some(progress.clone());
        self
    }
    /// Reject a proposed landing before sending a selection change.
    pub fn can_select(mut self, allow: impl Fn(usize) -> bool + 'static) -> Self {
        self.allowed = Some(Rc::new(allow));
        self
    }
    /// Disable snapping animations or use a custom spring.
    pub fn motion(mut self, spring: Option<SpringConfig>) -> Self {
        self.motion = spring;
        self
    }
}
fn frame(current: usize, n: usize, widths: &[f32]) -> Vec<(usize, f32, f32)> {
    let len = widths.len().min(n);
    let first = current.min(n - len);
    let total: f32 = widths[..len].iter().sum();
    let scale = if len < widths.len() { 1. / total } else { 1. };
    // Share the trailing overflow across the remaining transitions, even
    // when all slots have the same width.
    let tail = current - first;
    let mut x = (1. - total * scale).min(0.) * tail as f32 / len.saturating_sub(1).max(1) as f32;
    (first..first + len)
        .map(|i| {
            let width = widths[(i - first + len - tail) % len] * scale;
            let slot = (i, x, width);
            x += width;
            slot
        })
        .collect()
}
impl RenderOnce for PageView {
    fn render(mut self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        let mut view = div()
            .id(self.id.clone())
            .relative()
            .size_full()
            .overflow_hidden();
        let n = self.count;
        if n == 0 {
            return view;
        }
        let now = cx.background_executor().now();
        let index = self.index;
        let target = 0.;
        let min = -(index as f32);
        let max = (n - 1 - index) as f32;
        let state = w.use_keyed_state((self.id.clone(), "page-offset"), cx, |_, _| Position {
            index,
            value: SpringState {
                position: target,
                velocity: 0.,
            },
            updated: now,
            anchor: None,
            velocity: DragVelocity::default(),
        });
        let spring = self
            .motion
            .filter(|_| !cx.reduce_motion() && !w.system_preferences().reduce_motion);
        let jump = self
            .progress
            .as_ref()
            .is_some_and(|p| p.jump.replace(false));
        let x = state.update(cx, |s, _| {
            // Elapsed time belongs to the previous destination. Applying it after
            // rebasing would consume a new transition during the preceding idle time.
            let dt = now.saturating_duration_since(s.updated).as_secs_f32();
            s.updated = now;
            if !jump
                && s.anchor.is_none()
                && let Some(config) = spring
                && !config.is_settled(s.value, target, 0.001)
            {
                s.value = config.step(s.value, target, dt);
            }
            if s.index != index {
                let shift = if s.index > index {
                    (s.index - index) as f32
                } else {
                    -((index - s.index) as f32)
                };
                s.index = index;
                s.value.position += shift;
                if let Some(anchor) = &mut s.anchor {
                    *anchor += shift;
                }
                s.velocity = DragVelocity::default();
            }
            if jump {
                s.anchor = None;
                s.velocity = DragVelocity::default();
            }
            if s.anchor.is_none() {
                if !jump && spring.is_some_and(|config| !config.is_settled(s.value, target, 0.001))
                {
                    w.request_animation_frame();
                } else {
                    s.value = SpringState {
                        position: target,
                        velocity: 0.,
                    }
                }
            }
            s.value.position.clamp(min, max)
        });
        if let Some(progress) = self.progress {
            if progress.position.replace(Some((index, x))) != Some((index, x))
                && let Some(report) = progress.observer
            {
                cx.defer(move |cx| report(index, x, cx));
            }
        }
        let axis = self.axis;
        let vertical = matches!(axis, Axis::Vertical);
        let rtl = (!vertical && w.system_preferences().right_to_left) ^ self.reverse;
        let width_factor = if n < self.widths.len() {
            self.widths[0] / self.widths[..n].iter().sum::<f32>()
        } else {
            self.widths[0].min(1.)
        };
        let change = self.change;
        let swipe = drag_region(
            self.id.clone(),
            w,
            cx,
            move |_, _| Some(DragConstraint::Axis(axis)),
            move |e, b, w, cx| {
                let (distance, extent) = if vertical {
                    (e.start_position.y - e.position.y, b.size.height)
                } else {
                    (e.start_position.x - e.position.x, b.size.width)
                };
                let width = (f32::from(extent) * width_factor).max(1.);
                let delta = f32::from(distance) / width * if rtl { -1. } else { 1. };
                let now = cx.background_executor().now();
                let landing = state.update(cx, |s, cx| {
                    let base = *s.anchor.get_or_insert(s.value.position);
                    let p = (base + delta).clamp(min, max);
                    let speed = s.velocity.sample(now, p).clamp(-8., 8.);
                    s.value = SpringState {
                        position: p,
                        velocity: speed,
                    };
                    s.updated = now;
                    cx.notify();
                    if e.phase == TouchPhase::Moved {
                        return None;
                    }
                    s.anchor = None;
                    s.velocity = DragVelocity::default();
                    if e.phase != TouchPhase::Ended {
                        s.value.velocity = 0.;
                        return None;
                    }
                    // If a drag interrupts a previous snap, keep its visual origin but
                    // advance relative to the controlled destination on release.
                    let distance = delta;
                    let projected = (target + distance + speed * 0.16).clamp(min, max);
                    let mut next = if projected.abs() < self.threshold {
                        0.
                    } else {
                        projected.round()
                    };
                    if next == target && distance.abs() >= self.threshold && speed * distance >= 0.
                    {
                        next += distance.signum()
                    }
                    let next = next.clamp(min, max);
                    (next != target).then(|| index.saturating_add_signed(next as isize).min(n - 1))
                });
                if let Some(i) = landing
                    && self.allowed.as_ref().is_none_or(|allow| allow(i))
                {
                    change(i, w, cx)
                }
            },
        );
        view = view.child(swipe);
        let left = index.saturating_add_signed(x.floor() as isize).min(n - 1);
        let f = x - x.floor();
        let a = frame(left, n, &self.widths);
        let b = frame((left + 1).min(n - 1), n, &self.widths);
        let last = if f > 0. {
            b.last().unwrap().0
        } else {
            a.last().unwrap().0
        };
        for i in a[0].0..=last {
            let from = a.get(i - a[0].0);
            let to = i.checked_sub(b[0].0).and_then(|k| b.get(k));
            let (_, l0, w0) = from.copied().unwrap_or_else(|| (i, 1., to.unwrap().2));
            let (_, l1, w1) = to.copied().unwrap_or((i, -w0, w0));
            let width = w0 + (w1 - w0) * f;
            let l = l0 + (l1 - l0) * f;
            let x = if rtl { 1. - l - width } else { l };
            view = view.child(
                div()
                    .id(i)
                    .absolute()
                    .when_else(
                        vertical,
                        |el| el.top(relative(x)).h(relative(width)).w_full(),
                        |el| el.left(relative(x)).w(relative(width)).h_full(),
                    )
                    .child((self.render)(i, w, cx)),
            );
        }
        view
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[crate::test]
    fn page_change_after_idle_starts_at_the_visible_page(cx: &mut crate::TestAppContext) {
        use std::time::Duration;
        struct Pages(Rc<Cell<usize>>, PageProgress);
        impl Render for Pages {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                PageView::new("pages", 3, self.0.get(), |_, _, _| div(), |_, _, _| {})
                    .progress(&self.1)
            }
        }
        let index = Rc::new(Cell::new(0));
        let progress = PageProgress::default();
        let (_, cx) = cx.add_window_view(|_, _| Pages(index.clone(), progress.clone()));
        let draw = |cx: &mut crate::VisualTestContext| {
            cx.update(|w, cx| w.draw(cx).clear(cx));
            let (i, offset) = progress.position().unwrap();
            i as f32 + offset
        };
        assert_eq!(draw(cx), 0.);
        cx.executor().advance_clock(Duration::from_secs(5));
        index.set(1);
        assert_eq!(draw(cx), 0.);
        cx.executor().advance_clock(Duration::from_millis(60));
        let moving = draw(cx);
        assert!(moving > 0. && moving < 1.);
        index.set(2);
        assert!((draw(cx) - moving).abs() < 0.001);
        progress.jump();
        assert_eq!(draw(cx), 2.);
        cx.update(|_, cx| cx.set_reduce_motion(true));
        index.set(0);
        assert_eq!(draw(cx), 0.);
    }

    #[test]
    fn custom_weights_and_overflow_move_at_the_end() {
        let pages = PageView::new("test", 4, 0, |_, _, _| div(), |_, _, _| {}).weights([6, 3, 1]);
        let slots = frame(1, 2, &pages.widths);
        assert!((slots[1].2 - 2. / 3.).abs() < 0.0001);
        assert!((slots[1].1 + slots[1].2 - 1.).abs() < 0.0001);
        let xs = [2, 3, 4].map(|i| frame(i, 5, &[0.45; 3])[0].1);
        assert!(xs[0] > xs[1] && xs[1] > xs[2]);
    }

    #[test]
    fn last_weighted_page_fits_and_keeps_item_order() {
        let slots = frame(9, 10, &[0.55, 0.30, 0.15]);
        assert_eq!(slots.iter().map(|s| s.0).collect::<Vec<_>>(), vec![7, 8, 9]);
        assert_eq!(slots[2].2, 0.55);
        assert_eq!(frame(0, 1, &[0.8, 0.2]), vec![(0, 0., 1.)]);
    }
}
