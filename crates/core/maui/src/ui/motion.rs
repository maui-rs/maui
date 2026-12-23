use crate::{App, ElementId, SpringConfig, SpringState, Window};
use maui_scheduler::Instant;

struct Track {
    value: SpringState,
    goal: f32,
    updated: Instant,
    config: SpringConfig,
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
    let Some(config) =
        spring.filter(|_| !cx.reduce_motion() && !window.system_preferences().reduce_motion)
    else {
        return target;
    };
    let now = cx.background_executor().now();
    window.with_global_id(key.into(), |id, w| {
        w.with_element_state_mut(id, |slot, w| {
            let track = slot.get_or_insert_with(|| Track {
                value: SpringState {
                    position: target,
                    velocity: 0.,
                },
                goal: target,
                config,
                updated: now,
            });
            if track.value.position == target && track.goal == target && track.value.velocity == 0.
            {
                track.updated = now;
                return target;
            }
            let dt = now.saturating_duration_since(track.updated).as_secs_f32();
            track.value = track.config.step(track.value, track.goal, dt);
            track.updated = now;
            track.goal = target;
            track.config = config;
            if config.is_settled(track.value, target, 0.001) {
                track.value = SpringState {
                    position: target,
                    velocity: 0.,
                };
            } else {
                w.request_animation_frame();
            }
            track.value.position
        })
    })
}
