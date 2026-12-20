use std::{
    collections::BTreeSet,
    ffi::{CStr, OsStr, c_char, c_void},
    os::unix::ffi::OsStrExt,
    path::PathBuf,
};

/// System font files, including vendor and updated fonts exposed by the Android NDK.
pub fn system_font_paths() -> Vec<PathBuf> {
    if let Some(paths) = ndk_font_paths().filter(|paths| !paths.is_empty()) {
        return paths;
    }

    // The system font iterator was introduced in API 29. Earlier releases store
    // fonts on read-only partitions, with optional vendor additions.
    [
        "/system/fonts",
        "/product/fonts",
        "/system_ext/fonts",
        "/vendor/fonts",
    ]
    .into_iter()
    .map(PathBuf::from)
    .collect()
}

fn ndk_font_paths() -> Option<Vec<PathBuf>> {
    type Open = unsafe extern "C" fn() -> *mut c_void;
    type Next = unsafe extern "C" fn(*mut c_void) -> *mut c_void;
    type FilePath = unsafe extern "C" fn(*const c_void) -> *const c_char;
    type Close = unsafe extern "C" fn(*mut c_void);

    // SAFETY: Resolve the signatures from android/system_fonts.h and android/font.h
    // at runtime to keep the shared library loadable on API 21–28. Resolve all
    // symbols before acquiring the iterator. Each owned handle is closed once,
    // after copying the path, while the library is still loaded.
    unsafe {
        let library = libloading::Library::new("libandroid.so").ok()?;
        let open = library.get::<Open>(b"ASystemFontIterator_open").ok()?;
        let next = library.get::<Next>(b"ASystemFontIterator_next").ok()?;
        let close = library.get::<Close>(b"ASystemFontIterator_close").ok()?;
        let file_path = library.get::<FilePath>(b"AFont_getFontFilePath").ok()?;
        let close_font = library.get::<Close>(b"AFont_close").ok()?;

        let iterator = open();
        if iterator.is_null() {
            return None;
        }
        // A collection or variable font can appear once per face or instance.
        let mut files = BTreeSet::new();
        loop {
            let font = next(iterator);
            if font.is_null() {
                break;
            }
            let path = file_path(font);
            if !path.is_null() {
                let path = OsStr::from_bytes(CStr::from_ptr(path).to_bytes());
                files.insert(PathBuf::from(path));
            }
            close_font(font);
        }
        close(iterator);
        Some(files.into_iter().collect())
    }
}
