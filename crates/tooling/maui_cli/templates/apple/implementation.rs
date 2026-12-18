use super::DeviceInfo;

pub(super) struct PlatformInfo;

unsafe extern "C" {
    fn __SYMBOL__() -> i32;
}

impl DeviceInfo for PlatformInfo {
    fn operating_system(&self) -> &'static str {
        "__PLATFORM__"
    }

    fn system_level(&self) -> Option<u32> {
        // SAFETY: The Swift package exports this exact no-argument C function.
        u32::try_from(unsafe { __SYMBOL__() }).ok()
    }
}
