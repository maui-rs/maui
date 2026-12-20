#![doc = include_str!("../README.md")]
#![cfg(target_env = "ohos")]

mod fonts;
pub use fonts::system_font_paths;

use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, OhosNdkWindowHandle,
    WindowHandle,
};
use std::{ffi::c_void, ptr::NonNull, sync::Arc};

pub use maui_renderer_wgpu::{GpuContext, WgpuRenderer, WgpuSurfaceConfig};

#[link(name = "native_window")]
unsafe extern "C" {
    fn OH_NativeWindow_NativeObjectReference(window: *mut c_void) -> i32;
    fn OH_NativeWindow_NativeObjectUnreference(window: *mut c_void) -> i32;
}

/// Holds one reference to the host's `OHNativeWindow` across all clones.
#[derive(Clone, Debug)]
pub struct OhosWindow(Arc<WindowRef>);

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

impl OhosWindow {
    /// A resize may deliver another retained reference to the same surface.
    pub fn same_surface(&self, other: &Self) -> bool {
        self.0.ptr == other.0.ptr
    }

    /// Retain a native window and leave ownership of the original reference with the caller.
    /// Unconfigure the renderer before the host invalidates the surface.
    ///
    /// # Safety
    /// A non-null pointer must identify a live `OHNativeWindow` throughout this call.
    /// The host must serialize surface destruction with drawing and release the
    /// renderer's surface before the native surface becomes unusable.
    pub unsafe fn retain(window: *mut c_void) -> Result<Self, HandleError> {
        let window = NonNull::new(window).ok_or(HandleError::Unavailable)?;
        // SAFETY: The caller guarantees a live window. The null case was rejected above.
        if unsafe { OH_NativeWindow_NativeObjectReference(window.as_ptr()) } != 0 {
            return Err(HandleError::Unavailable);
        }
        Ok(Self(Arc::new(WindowRef { ptr: window })))
    }
}

impl Drop for WindowRef {
    fn drop(&mut self) {
        // SAFETY: Paired with the successful retain. Only the last clone releases it.
        unsafe {
            OH_NativeWindow_NativeObjectUnreference(self.ptr.as_ptr());
        }
    }
}

impl HasWindowHandle for OhosWindow {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let handle = OhosNdkWindowHandle::new(self.0.ptr);
        // SAFETY: The native reference is retained for the full borrow of self.
        Ok(unsafe { WindowHandle::borrow_raw(handle.into()) })
    }
}

impl HasDisplayHandle for OhosWindow {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Ok(DisplayHandle::ohos())
    }
}
