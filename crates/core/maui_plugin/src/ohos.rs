//! Device information for plugins sharing the HarmonyOS target.

use std::{
    ffi::{CStr, c_char},
    sync::LazyLock,
};

#[link(name = "deviceinfo_ndk.z")]
unsafe extern "C" {
    fn OH_GetDeviceType() -> *const c_char;
}

/// The native HarmonyOS device type (for example `phone`, `tablet`, `2in1`
/// or `wearable`). A system reporting `default` is left unclassified.
pub fn device_type() -> &'static str {
    static DEVICE: LazyLock<String> = LazyLock::new(|| {
        // SAFETY: deviceinfo.h returns a system-owned, NUL-terminated string.
        // Copy it immediately. No foreign pointer is retained.
        unsafe {
            let name = OH_GetDeviceType();
            if name.is_null() {
                return "default".to_owned();
            }
            CStr::from_ptr(name).to_string_lossy().into_owned()
        }
    });
    &DEVICE
}
