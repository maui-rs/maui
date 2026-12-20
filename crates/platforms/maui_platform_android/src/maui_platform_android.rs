#![doc = include_str!("../README.md")]
#![cfg(target_os = "android")]

mod fonts;
pub use fonts::system_font_paths;

use raw_window_handle::{
    AndroidNdkWindowHandle, DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle,
    WindowHandle,
};
use std::{ffi::c_void, ptr::NonNull, sync::Arc};

pub use maui_renderer_wgpu::{GpuContext, WgpuRenderer, WgpuSurfaceConfig};

#[link(name = "android")]
unsafe extern "C" {
    fn ANativeWindow_acquire(window: *mut c_void);
    fn ANativeWindow_release(window: *mut c_void);
}

/// Holds one reference to the host's `ANativeWindow` across all clones.
#[derive(Clone, Debug)]
pub struct AndroidWindow(Arc<WindowRef>);

#[derive(Debug)]
struct WindowRef {
    ptr: NonNull<c_void>,
}

// SAFETY: This only transports an opaque, retained native window. Its final
// reference may be released by any thread. It never touches the host UI object.
unsafe impl Send for WindowRef {}
// SAFETY: Shared access only copies the handle. The reference is released once
// after the last clone drops. Surface access is coordinated by the host.
unsafe impl Sync for WindowRef {}

impl AndroidWindow {
    /// Retain a native window and leave ownership of the original reference with the caller.
    /// Unconfigure the renderer before the host invalidates the surface.
    ///
    /// # Safety
    /// A non-null pointer must identify a live `ANativeWindow` throughout this call.
    /// The host must serialize surface destruction with drawing and release the
    /// renderer's surface before the native surface becomes unusable.
    pub unsafe fn retain(window: *mut c_void) -> Result<Self, HandleError> {
        let window = NonNull::new(window).ok_or(HandleError::Unavailable)?;
        // SAFETY: The caller guarantees a live window. The null case was rejected above.
        unsafe { ANativeWindow_acquire(window.as_ptr()) };
        Ok(Self(Arc::new(WindowRef { ptr: window })))
    }
}

impl Drop for WindowRef {
    fn drop(&mut self) {
        // SAFETY: Paired with the successful retain. Only the last clone releases it.
        unsafe {
            ANativeWindow_release(self.ptr.as_ptr());
        }
    }
}

impl HasWindowHandle for AndroidWindow {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let handle = AndroidNdkWindowHandle::new(self.0.ptr);
        // SAFETY: The native reference is retained for the full borrow of self.
        Ok(unsafe { WindowHandle::borrow_raw(handle.into()) })
    }
}

impl HasDisplayHandle for AndroidWindow {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Ok(DisplayHandle::android())
    }
}

#[link(name = "android")]
unsafe extern "C" {
    fn ANativeWindow_fromSurface(env: *mut c_void, surface: *mut c_void) -> *mut c_void;
}

/// Borrow the surface's window for the duration of a JNI callback.
///
/// # Safety
/// Both parameters must be valid JNI references on the current thread.
pub unsafe fn with_surface(
    env: *mut c_void,
    surface: *mut c_void,
    attach: impl FnOnce(*mut c_void) -> bool,
) -> bool {
    if env.is_null() || surface.is_null() {
        return false;
    }
    // SAFETY: Both JNI arguments are live for this callback.
    let Some(ptr) = NonNull::new(unsafe { ANativeWindow_fromSurface(env, surface) }) else {
        return false;
    };
    let window = WindowRef { ptr };
    attach(window.ptr.as_ptr())
}
