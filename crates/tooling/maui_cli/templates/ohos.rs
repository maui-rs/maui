use super::DeviceInfo;

pub(super) struct PlatformInfo;

#[link(name = "deviceinfo_ndk.z")]
unsafe extern "C" {
    fn OH_GetSdkApiVersion() -> i32;
}

impl DeviceInfo for PlatformInfo {
    fn operating_system(&self) -> &'static str {
        "ohos"
    }

    fn system_level(&self) -> Option<u32> {
        // SAFETY: The OpenHarmony deviceinfo.h API has no arguments or ownership transfer.
        let level = unsafe { OH_GetSdkApiVersion() };
        u32::try_from(level).ok().filter(|level| *level != 0)
    }
}
