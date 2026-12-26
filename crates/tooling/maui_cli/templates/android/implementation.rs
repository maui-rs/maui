use super::DeviceInfo;
use std::sync::atomic::{AtomicU32, Ordering};

pub(super) struct PlatformInfo(pub(super) maui_plugin::host::Adapter);

// Android's SDK level is process-wide. Do not store Activity or JNI references here.
static SDK: AtomicU32 = AtomicU32::new(0);

// SAFETY: The generated Kotlin class owns a package-specific static JNI symbol.
#[unsafe(export_name = "__JNI__")]
pub extern "system" fn publish_level(
    _env: *mut std::ffi::c_void,
    _class: *mut std::ffi::c_void,
    level: i32,
) {
    SDK.store(u32::try_from(level).unwrap_or(0), Ordering::Release);
}

impl DeviceInfo for PlatformInfo {
    fn operating_system(&self) -> &'static str {
        "android"
    }

    fn device_platform(&self) -> maui_plugin::Reply<'_, Result<String, String>> {
        Box::pin(async move {
            self.0.call("operatingSystem", vec![]).await.map_err(|err| err.to_string())
        })
    }

    fn system_level(&self) -> Option<u32> {
        std::num::NonZeroU32::new(SDK.load(Ordering::Acquire)).map(Into::into)
    }
}
