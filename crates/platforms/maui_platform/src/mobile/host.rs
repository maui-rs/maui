//! Event-loop adapters. Only changes to host controls cross the bridge.
//! Input is delivered on the UI thread, never during a MAUI paint pass.
use super::*;

#[cfg(target_os = "android")]
pub mod android;

#[derive(Default)]
pub(super) struct WindowHost {
    pub initialized: Cell<bool>,
    pub title: state::WindowTitle,
    pub back_origin: Cell<Option<Point<Pixels>>>,
    pub cursor: Cell<CursorStyle>,
    pub window_action: Cell<Option<&'static str>>,
    pub requested_size: Cell<Option<[f32; 2]>>,
    pub maximized: Cell<bool>,
    pub fullscreen: Cell<bool>,
    pub reader: Cell<bool>,
    pub semantics: RefCell<HostSemantics>,
    pub capabilities: Cell<WindowCapabilities>,
    pub preferences: RefCell<SystemPreferences>,
    pub insets: RefCell<WindowInsets>,
    pub dark: Cell<bool>,
    pub dark_bars: Cell<Option<bool>>,
    pub back: Cell<bool>,
    pub keyboard: Cell<bool>,
    pub show_requested: Cell<bool>,
    pub configuration: RefCell<TextInputConfiguration>,
    pub focus: Cell<Option<FocusId>>,
    generation: Cell<u32>,
    changed: Cell<bool>,
}

impl WindowHost {
    pub(super) fn next_editor(&self) {
        self.generation.set(self.generation.get().wrapping_add(1));
        self.invalidate()
    }
    pub(super) fn invalidate(&self) {
        self.changed.set(true);
        #[cfg(any(target_os = "android", target_env = "ohos"))]
        wake();
        #[cfg(any(target_os = "tvos", target_os = "watchos"))]
        apple::invalidate();
    }
}

#[cfg(any(target_os = "android", target_env = "ohos"))]
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(any(target_os = "android", target_env = "ohos"))]
static REQUESTED: AtomicBool = AtomicBool::new(false);

#[cfg(any(target_os = "android", target_env = "ohos"))]
pub(super) fn begin_frame() {
    REQUESTED.store(false, Ordering::Release)
}

#[cfg(any(target_os = "android", target_env = "ohos"))]
pub(super) fn wake() {
    if REQUESTED.swap(true, Ordering::AcqRel) {
        return;
    }
    #[cfg(target_os = "android")]
    android::wake();
    #[cfg(target_env = "ohos")]
    {
        unsafe extern "C" {
            fn maui_host_wake();
        }
        // SAFETY: the N-API adapter serializes changes to its threadsafe function.
        unsafe { maui_host_wake() }
    }
}

fn send_state() -> Option<String> {
    let p = session()?;
    let host = &p.host;
    #[cfg(any(target_os = "android", target_env = "ohos"))]
    let plugins = maui_plugin::host::mobile::drain();
    #[cfg(not(any(target_os = "android", target_env = "ohos")))]
    let plugins: Vec<serde_json::Value> = Vec::new();
    if !host.changed.replace(false) && plugins.is_empty() {
        return None;
    }
    let editor = if host.keyboard.get() {
        let mut handler = p.input_handler.take();
        let value = handler.as_mut().and_then(HostEdit::read);
        if let Some(h) = handler {
            p.input_handler.borrow_mut().get_or_insert(h);
        }
        value
    } else {
        None
    };
    let config = host.configuration.borrow();
    let mut semantics = host.semantics.borrow_mut();
    Some(serde_json::json!({
        "cursor":format!("{:?}",host.cursor.get()),
        "plugins": plugins,
        "operation":host.window_action.take(),
        "title":host.title.take_update(),
        "size":host.requested_size.take(),
        "semantics":semantics.changed(),
        "show":host.show_requested.replace(false),
        "session":host.generation.get(),"editor":editor,
        "keyboard":config.purpose.input_mode(),"password":config.purpose==TextInputPurpose::Password,
        "autofill":config.autofill.unwrap_or_default(),
        "action":format!("{:?}",config.input_action),
        "multiline":config.multiline && config.purpose != TextInputPurpose::Password,
        "capitalize":format!("{:?}",config.autocapitalize),
        "suggestions":config.suggestions,"autocorrect":config.autocorrect,
        "darkBars":host.dark_bars.get().unwrap_or_else(|| host.dark.get()),
        "back":host.back.get()
    }).to_string())
}

pub(crate) fn receive(message: &str) {
    let Some(p) = session() else { return };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(message) else {
        return;
    };
    let host = &p.host;
    let flag = |name: &str| value[name].as_bool().unwrap_or(false);
    let number = |name: &str| value[name].as_f64().unwrap_or_default() as f32;
    match value["type"].as_str() {
        Some("semantics") if p.active.get() => {
            if let Some(id) = value["id"].as_str() {
                let name = value["action"].as_str().unwrap_or(if flag("focus") {
                    "focus"
                } else {
                    "click"
                });
                let range = value["start"]
                    .as_u64()
                    .zip(value["end"].as_u64())
                    .and_then(|(a, b)| Some([usize::try_from(a).ok()?, usize::try_from(b).ok()?]));
                host.semantics
                    .borrow()
                    .dispatch(id, name, value["text"].as_str(), range);
            }
        }
        Some("settings") => {
            use WindowCapabilities as C;
            let mut caps = C::APP_LIFECYCLE;
            let scale = number("scale");
            caps.set(C::TEXT_SCALE, scale.is_finite() && scale > 0.);
            for (field, cap) in [
                ("contrast", C::HIGH_CONTRAST),
                ("reduce", C::REDUCE_MOTION),
                ("rtl", C::LAYOUT_DIRECTION),
                ("dark", C::SYSTEM_THEME),
            ] {
                caps.set(cap, value[field].is_boolean());
            }
            if flag("desktop") {
                caps |= C::FULLSCREEN;
                caps |= C::MINIMIZE | C::MAXIMIZE | C::RESIZE | C::CURSOR;
            }
            if flag("barAppearance") {
                caps |= C::SYSTEM_BAR_APPEARANCE;
            }
            if flag("cursor") {
                caps |= C::CURSOR;
            }
            host.maximized.set(flag("maximized"));
            host.fullscreen.set(!flag("desktop") || flag("fullscreen"));
            if flag("accessibility") {
                caps |= C::ACCESSIBILITY;
            }
            host.reader
                .set(flag("reader") && caps.contains(C::ACCESSIBILITY));
            host.semantics.borrow_mut().activate(host.reader.get());
            if flag("entry") {
                caps |= C::TEXT_ENTRY | C::SOFT_KEYBOARD;
            }
            if flag("ime") {
                caps |= C::TEXT_ENTRY | C::TEXT_INPUT | C::SOFT_KEYBOARD;
            }
            if flag("mobile") {
                caps |= C::KEYBOARD | C::BACK_INTERCEPTION | C::SYSTEM_BACK;
                if flag("clipboard") {
                    caps |= C::CLIPBOARD;
                }
            }
            if flag("insets") {
                caps |= C::INSETS;
            }
            if flag("memory") {
                caps |= C::MEMORY_WARNING;
            }
            if flag("urls") {
                caps |= C::OPEN_URLS | C::LAUNCH_URLS;
            }
            let initialized = !host.initialized.replace(true);
            let caps_changed = host.capabilities.replace(caps) != caps || initialized;
            let language =
                SystemPreferences::from_locale(value["locale"].as_str().map(str::to_owned));
            let prefs = SystemPreferences {
                right_to_left: value["rtl"].as_bool().unwrap_or(language.right_to_left),
                locale: language.locale,
                text_scale: if scale.is_finite() && scale > 0. {
                    scale.clamp(0.5, 4.)
                } else {
                    1.
                },
                high_contrast: flag("contrast"),
                reduce_motion: flag("reduce"),
                reduce_transparency: flag("reduceTransparency"),
            };
            let changed = host.dark.replace(flag("dark")) != flag("dark");
            let previous = host.preferences.replace(prefs.clone());
            if previous.text_scale != prefs.text_scale
                && let Some(f) = p.scale_changed.borrow_mut().as_mut()
            {
                f()
            }
            if changed || previous != prefs || caps_changed {
                if let Some(f) = p.appearance.borrow_mut().as_mut() {
                    f()
                }
                FrameChanges::request(&p.changes, false);
            }
            host.invalidate()
        }
        Some("insets") => {
            let edge = |name: &str| px(number(name).max(0.));
            let insets = WindowInsets {
                safe_area: Edges {
                    top: edge("top"),
                    bottom: edge("bottom"),
                    left: edge("left"),
                    right: edge("right"),
                },
                ime: Edges {
                    bottom: edge("ime"),
                    ..Default::default()
                },
                corner_radii: Corners::all(edge("radius")),
            };
            if host.insets.replace(insets.clone()) != insets
                && let Some(f) = p.insets.borrow_mut().as_mut()
            {
                f(insets)
            }
        }
        Some("edit" | "confirm" | "dismiss") => {
            if value["session"].as_u64() != Some(u64::from(host.generation.get()))
                || !host.keyboard.get()
                || !p.active.get()
            {
                return;
            }
            if value["type"] == "dismiss" {
                host.keyboard.set(false);
                host.next_editor();
                return;
            }
            let confirm = value["type"] == "confirm";
            if let Ok(edit) = serde_json::from_value::<HostEdit>(value)
                && let Some(mut h) = p.input_handler.take()
            {
                let applied = edit.apply(&mut h);
                p.input_handler.borrow_mut().get_or_insert(h);
                if applied && confirm && edit.mark.is_none() {
                    p.pending
                        .borrow_mut()
                        .extend(PlatformInput::key_press("enter", Modifiers::default()));
                }
            }
        }
        #[cfg(any(target_os = "android", target_env = "ohos"))]
        Some("pluginDisconnect") => maui_plugin::host::mobile::cancel_all(),
        #[cfg(any(target_os = "android", target_env = "ohos"))]
        Some("plugin") => maui_plugin::host::mobile::complete(&value),
        Some("url") => {
            if let Some(url) = value["url"].as_str().filter(|s| !s.is_empty())
                && let Some(f) = p.open_urls.borrow_mut().as_mut()
            {
                f(vec![url.to_owned()])
            }
        }
        Some("back") if host.back.get() && p.active.get() => {
            use BackGesturePhase::*;
            let phase = value["phase"].as_str().unwrap_or("commit");
            let mut origin = host.back_origin.get();
            if phase == "start" || (origin.is_none() && phase == "commit") {
                let start_position = if value["x"].is_number() {
                    point(px(number("x")), px(number("y")))
                } else {
                    p.display.bounds().center()
                };
                host.back_origin.set(Some(start_position));
                origin = Some(start_position);
                p.pending
                    .borrow_mut()
                    .push(PlatformInput::BackGesture(BackGestureEvent {
                        start_position,
                        phase: Started,
                        progress: 0.,
                    }));
            }
            if let Some(start_position) = origin
                && phase != "start"
            {
                let (phase, progress) = match phase {
                    "progress" => (Progressed, number("progress").clamp(0., 1.)),
                    "cancel" => (Cancelled, 0.),
                    "commit" => (Committed, 1.),
                    _ => return,
                };
                if phase != Progressed {
                    host.back_origin.set(None)
                }
                p.pending
                    .borrow_mut()
                    .push(PlatformInput::BackGesture(BackGestureEvent {
                        start_position,
                        phase,
                        progress,
                    }));
            }
        }
        Some("key") if p.active.get() => {
            let Some(key) = value["key"].as_str() else {
                return;
            };
            let keystroke = Keystroke {
                key: key.into(),
                key_char: value["text"].as_str().map(str::to_owned),
                modifiers: Modifiers {
                    control: flag("ctrl"),
                    alt: flag("alt"),
                    shift: flag("shift"),
                    platform: flag("meta"),
                    ..Default::default()
                },
            };
            p.pending.borrow_mut().push(if flag("down") {
                PlatformInput::KeyDown(KeyDownEvent {
                    keystroke,
                    is_held: flag("repeat"),
                    prefer_character_input: false,
                })
            } else {
                PlatformInput::KeyUp(KeyUpEvent { keystroke })
            });
        }
        _ => return,
    }
    #[cfg(any(target_os = "android", target_env = "ohos"))]
    wake();
    #[cfg(any(target_os = "tvos", target_os = "watchos"))]
    apple::invalidate();
}

#[cfg(not(target_os = "android"))]
/// # Safety
/// The input points to n UTF-8 bytes or is null. The caller must copy
/// the reply immediately and provide a writable length.
pub unsafe fn exchange(message: *const u8, n: usize, len: *mut usize) -> *const u8 {
    if !message.is_null() {
        // SAFETY: the N-API wrapper retains the buffer for this call.
        if let Ok(text) = std::str::from_utf8(unsafe { std::slice::from_raw_parts(message, n) }) {
            receive(text);
        }
        return std::ptr::null();
    }
    if len.is_null() {
        return std::ptr::null();
    }
    let Some(state) = send_state() else {
        return std::ptr::null();
    };
    // SAFETY: the host provided a writable size_t.
    unsafe { *len = state.len() }
    HOST.with(|host| {
        host.reply.replace(state);
        host.reply.borrow().as_ptr()
    })
}

#[cfg(target_env = "ohos")]
/// # Safety
/// N-API passes a callback that copies the slice before returning.
pub unsafe fn take_plugin_buffer(
    id: u32,
    state: *mut std::ffi::c_void,
    copy: unsafe extern "C" fn(*mut std::ffi::c_void, *const u8, usize),
) {
    if let Some(bytes) = maui_plugin::host::mobile::take_bytes(id) {
        // SAFETY: the owning vector stays alive for the entire callback.
        unsafe { copy(state, bytes.as_ptr(), bytes.len()) };
    }
}
#[cfg(target_env = "ohos")]
/// # Safety
/// data is an N-API ArrayBuffer borrowed for the duration of this call.
pub unsafe fn reply_plugin_buffer(id: u32, data: *const u8, n: usize) {
    let bytes = if n == 0 {
        Vec::new()
    } else if data.is_null() {
        return;
    } else {
        // SAFETY: N-API supplies n bytes of contiguous array storage.
        unsafe { std::slice::from_raw_parts(data, n) }.to_vec()
    };
    maui_plugin::host::mobile::reply_bytes(id, bytes);
}
