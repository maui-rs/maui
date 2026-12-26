use super::DeviceInfo;

pub(super) struct PlatformInfo(pub(super) maui_plugin::host::Adapter);

#[link(name = "deviceinfo_ndk.z")]
unsafe extern "C" {
    fn OH_GetSdkApiVersion() -> i32;
}

impl DeviceInfo for PlatformInfo {
    fn operating_system(&self) -> &'static str {
        "ohos"
    }

    fn device_platform(&self) -> maui_plugin::Reply<'_, Result<String, String>> {
        Box::pin(async move {
            self.0.call("operatingSystem", vec![]).await.map_err(|err| err.to_string())
        })
    }

    fn system_level(&self) -> Option<u32> {
        // SAFETY: The OpenHarmony deviceinfo.h API has no arguments or ownership transfer.
        let level = unsafe { OH_GetSdkApiVersion() };
        u32::try_from(level).ok().filter(|level| *level != 0)
    }
}
