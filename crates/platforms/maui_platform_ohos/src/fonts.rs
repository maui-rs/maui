use std::{
    ffi::{CStr, OsStr, c_char, c_int, c_void},
    os::unix::ffi::OsStrExt,
    path::PathBuf,
};

// OH_Drawing_FontConfigInfo in native_drawing/drawing_text_typography.h.
#[repr(C)]
struct FontConfigInfo {
    directory_count: usize,
    generic_count: usize,
    fallback_count: usize,
    directories: *const *const c_char,
    generics: *mut c_void,
    fallbacks: *mut c_void,
}

/// Prefer product-specific paths. Some hosts expose only the system font
/// directory and do not make the drawing library available to the process.
pub fn system_font_paths() -> Vec<PathBuf> {
    configured_font_paths()
        .filter(|paths| !paths.is_empty())
        .unwrap_or_else(|| vec!["/system/fonts".into()])
}

fn configured_font_paths() -> Option<Vec<PathBuf>> {
    type GetConfig = unsafe extern "C" fn(*mut c_int) -> *mut FontConfigInfo;
    type DestroyConfig = unsafe extern "C" fn(*mut FontConfigInfo);
    let mut paths = Vec::new();
    let mut error = 0;
    // SAFETY: The system owns all strings in the returned config. Copy each
    // before destroying the config and never dereference a failed result.
    unsafe {
        let library = libloading::Library::new("libnative_drawing.so").ok()?;
        let get = library
            .get::<GetConfig>(b"OH_Drawing_GetSystemFontConfigInfo")
            .ok()?;
        let destroy = library
            .get::<DestroyConfig>(b"OH_Drawing_DestroySystemFontConfigInfo")
            .ok()?;
        let config = get(&mut error);
        if !config.is_null() {
            if error == 0 && !(*config).directories.is_null() {
                for index in 0..(*config).directory_count {
                    let ptr = *(*config).directories.add(index);
                    if !ptr.is_null() {
                        let path = PathBuf::from(OsStr::from_bytes(CStr::from_ptr(ptr).to_bytes()));
                        if path.is_absolute() && !paths.contains(&path) {
                            paths.push(path);
                        }
                    }
                }
            }
            destroy(config);
        }
    }
    Some(paths)
}
