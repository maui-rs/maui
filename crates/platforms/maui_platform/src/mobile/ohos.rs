//! Hardware input on HarmonyOS. ArkUI pointer coordinates are already in vp.
use super::*;
use std::{collections::HashSet, time::Instant};

#[derive(Default)]
pub(super) struct Input {
    pub(super) position: Cell<Point<Pixels>>,
    pub(super) hovered: Cell<bool>,
    pub(super) modifiers: Cell<Modifiers>,
    pub(super) capslock: Cell<Capslock>,
    pressed: Cell<Option<MouseButton>>,
    click: Cell<Option<(MouseButton, Point<Pixels>, Instant, usize)>>,
    keys: RefCell<HashSet<u32>>,
}

impl Input {
    pub(super) fn reset(&self) {
        self.pressed.set(None);
        self.click.set(None);
        self.keys.borrow_mut().clear();
        self.hovered.set(false);
        self.modifiers.set(Modifiers::default());
    }

    fn flags(&self, flags: u32) -> Modifiers {
        Modifiers {
            control: flags & 1 != 0,
            alt: flags & 2 != 0,
            shift: flags & 4 != 0,
            platform: self
                .keys
                .borrow()
                .iter()
                .any(|key| matches!(key, 2076 | 2077)),
            function: false,
        }
    }

    fn click_count(&self, button: MouseButton, position: Point<Pixels>) -> usize {
        let now = Instant::now();
        let count = self
            .click
            .get()
            .filter(|(last, point, time, _)| {
                *last == button
                    && now.duration_since(*time) < Duration::from_millis(500)
                    && (point.x - position.x).abs() < px(4.)
                    && (point.y - position.y).abs() < px(4.)
            })
            .map_or(1, |(_, _, _, count)| count + 1);
        self.click.set(Some((button, position, now, count)));
        count
    }

    pub(super) fn dispatch(
        &self,
        event: PlatformInput,
        input: &mut dyn FnMut(PlatformInput) -> DispatchEventResult,
        handler: &RefCell<Option<PlatformInputHandler>>,
    ) {
        let text = match &event {
            PlatformInput::KeyDown(e) => e.keystroke.key_char.clone(),
            _ => None,
        };
        let result = input(event);
        if result.propagate
            && !result.default_prevented
            && let Some(text) = text
            && let Some(mut h) = handler.take()
        {
            h.replace_text_in_range(None, &text);
            handler.borrow_mut().get_or_insert(h);
        }
    }
}

pub fn reset_input() {
    if let Some(p) = session() {
        let state = &p.peripherals;
        if state.modifiers.get() != Modifiers::default() {
            p.pending
                .borrow_mut()
                .push(PlatformInput::ModifiersChanged(ModifiersChangedEvent {
                    modifiers: Modifiers::default(),
                    capslock: state.capslock.get(),
                }));
        }
        state.reset();
    }
}

pub fn pointer(action: i32, button: i32, x: f32, y: f32, flags: u32, dx: f32, dy: f32) {
    if ![x, y, dx, dy].into_iter().all(f32::is_finite) {
        return;
    }
    let Some(p) = session().filter(|p| p.active.get()) else {
        return;
    };
    let state = &p.peripherals;
    let position = if action == 3 {
        state.position.get()
    } else {
        point(px(x), px(y))
    };
    let modifiers = if action == 3 {
        state.modifiers.get()
    } else {
        state.flags(flags)
    };
    let was_hovered = state.hovered.get();
    let event = match action {
        0 | 1 => {
            let button = match button {
                0 => MouseButton::Left,
                1 => MouseButton::Right,
                2 => MouseButton::Middle,
                3 => MouseButton::Navigate(NavigationDirection::Back),
                4 => MouseButton::Navigate(NavigationDirection::Forward),
                _ => return,
            };
            if action == 0 {
                state.pressed.set(Some(button));
                PlatformInput::MouseDown(MouseDownEvent {
                    button,
                    position,
                    modifiers,
                    click_count: state.click_count(button, position),
                    first_mouse: false,
                })
            } else {
                state.pressed.set(None);
                PlatformInput::MouseUp(MouseUpEvent {
                    button,
                    position,
                    modifiers,
                    click_count: state.click.get().map_or(1, |c| c.3),
                })
            }
        }
        2 => PlatformInput::MouseMove(MouseMoveEvent {
            position,
            modifiers,
            pressed_button: state.pressed.get(),
        }),
        3 => PlatformInput::MouseExited(MouseExitEvent {
            position,
            modifiers,
            pressed_button: state.pressed.take(),
        }),
        4 if dx != 0. || dy != 0. => PlatformInput::Scroll(ScrollEvent {
            position,
            modifiers,
            delta: ScrollDelta::Pixels(point(px(dx), px(dy))),
            touch_phase: TouchPhase::Moved,
            source: ScrollSource::Pointer,
        }),
        _ => return,
    };
    state.position.set(position);
    state.hovered.set(action != 3);
    if was_hovered != state.hovered.get()
        && let Some(f) = p.hover.borrow_mut().as_mut()
    {
        f(!was_hovered)
    }
    state.modifiers.set(modifiers);
    p.pending.borrow_mut().push(event);
}

/// HarmonyOS KeyCode is stable across keyboard layouts. Use Unicode for text.
pub fn key(down: bool, code: u32, unicode: u32, flags: u32) {
    let Some(p) = session().filter(|p| p.active.get()) else {
        return;
    };
    let state = &p.peripherals;
    let held = if down {
        !state.keys.borrow_mut().insert(code)
    } else {
        state.keys.borrow_mut().remove(&code);
        false
    };
    let modifiers = state.flags(flags);
    let capslock = Capslock { on: flags & 8 != 0 };
    let old = (
        state.modifiers.replace(modifiers),
        state.capslock.replace(capslock),
    );
    let mut pending = p.pending.borrow_mut();
    if old != (modifiers, capslock) {
        pending.push(PlatformInput::ModifiersChanged(ModifiersChangedEvent {
            modifiers,
            capslock,
        }));
    }
    let character = char::from_u32(unicode).filter(|c| !c.is_control());
    let key = match code {
        2000..=2009 => (code - 2000).to_string(),
        2017..=2042 => char::from(b'a' + (code - 2017) as u8).to_string(),
        2090..=2101 => format!("f{}", code - 2089),
        2012 => "up".into(),
        2013 => "down".into(),
        2014 => "left".into(),
        2015 => "right".into(),
        2049 => "tab".into(),
        2050 => "space".into(),
        2016 | 2054 | 2119 => "enter".into(),
        2055 => "backspace".into(),
        2068 => "pageup".into(),
        2069 => "pagedown".into(),
        2070 => "escape".into(),
        2071 => "delete".into(),
        2081 => "home".into(),
        2082 => "end".into(),
        2083 => "insert".into(),
        _ => match character {
            Some(c) => c.to_lowercase().to_string(),
            None => return,
        },
    };
    let key_char = character
        .filter(|_| !modifiers.control && !modifiers.platform && !modifiers.alt)
        .map(|c| c.to_string());
    let keystroke = Keystroke {
        modifiers,
        key,
        key_char,
    };
    pending.push(if down {
        PlatformInput::KeyDown(KeyDownEvent {
            keystroke,
            is_held: held,
            prefer_character_input: false,
        })
    } else {
        PlatformInput::KeyUp(KeyUpEvent { keystroke })
    });
}
