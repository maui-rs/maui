//! A frame returns zero for idle, a positive request ID for reads, or its
//! negative for writes. The host only copies text while handling a request.
use super::session;

pub fn command() -> i32 {
    session()
        .and_then(|p| {
            p.clipboard
                .start(|id, text| if text.is_some() { -id } else { id })
        })
        .unwrap_or(0)
}

fn reply(id: i32, status: i32, text: Option<String>) {
    if let Some(p) = session() {
        p.clipboard.complete(id, status, text);
    }
}

#[cfg(target_os = "android")]
use std::ffi::c_void;

/// Forward Android editing shortcuts to the focused MAUI editor. Android
/// delivers dedicated clipboard keys without a Ctrl modifier.
#[cfg(target_os = "android")]
pub fn shortcut(code: i32) -> bool {
    use maui::{KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, PlatformInput};
    let Some(p) = session() else {
        return false;
    };
    if !p.active.get() || p.input_handler.borrow().is_none() {
        return false;
    }
    let Some(key @ ('a' | 'c' | 'x' | 'v')) = char::from_u32(code as u32) else {
        return false;
    };
    let keystroke = Keystroke {
        modifiers: Modifiers::control(),
        key: key.to_string(),
        key_char: None,
    };
    let mut pending = p.pending.borrow_mut();
    pending.push(PlatformInput::KeyDown(KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    }));
    pending.push(PlatformInput::KeyUp(KeyUpEvent { keystroke }));
    true
}

/// # Safety
/// `env` must be the current thread's JNI environment.
#[cfg(target_os = "android")]
pub unsafe fn text(env: *mut c_void) -> *mut c_void {
    let env = env.cast::<jni_sys::JNIEnv>();
    session()
        .and_then(|p| {
            p.clipboard.with_text(|text| {
                let units: Vec<_> = text.encode_utf16().collect();
                let Ok(len) = i32::try_from(units.len()) else {
                    return std::ptr::null_mut();
                };
                // SAFETY: JNI copies exactly len UTF-16 units before returning.
                unsafe { ((**env).NewString.unwrap())(env, units.as_ptr(), len).cast() }
            })
        })
        .unwrap_or(std::ptr::null_mut())
}

/// # Safety
/// `env` must be the current JNI environment and `text` a local String or null.
#[cfg(target_os = "android")]
pub unsafe fn complete(env: *mut c_void, id: i32, status: i32, text: *mut c_void) {
    let env = env.cast::<jni_sys::JNIEnv>();
    let value = if text.is_null() {
        None
    } else {
        // SAFETY: copy the entire local String while the VM retains it.
        let units = unsafe {
            let api = &**env;
            let len = (api.GetStringLength.unwrap())(env, text.cast());
            let mut units = vec![0u16; len as usize];
            (api.GetStringRegion.unwrap())(env, text.cast(), 0, len, units.as_mut_ptr());
            units
        };
        Some(String::from_utf16_lossy(&units))
    };
    reply(id, status, value);
}

/// # Safety
/// `len` is writable. Copy the returned bytes before the next host call.
#[cfg(target_env = "ohos")]
pub unsafe fn text(len: *mut usize) -> *const u8 {
    session()
        .and_then(|p| {
            p.clipboard.with_text(|text| {
                // SAFETY: the N-API adapter passes a pointer to its local size_t.
                unsafe { *len = text.len() };
                text.as_ptr()
            })
        })
        .unwrap_or(std::ptr::null())
}

/// # Safety
/// A non-null `text` must be readable for `len` bytes until this function returns.
#[cfg(target_env = "ohos")]
pub unsafe fn complete(id: i32, status: i32, text: *const u8, len: usize) {
    let value = if text.is_null() {
        None
    } else {
        // SAFETY: the N-API caller retains the buffer for this call.
        let bytes = unsafe { std::slice::from_raw_parts(text, len) };
        let Ok(value) = std::str::from_utf8(bytes) else {
            return reply(id, 3, None);
        };
        Some(value.to_owned())
    };
    reply(id, status, value);
}
