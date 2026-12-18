use super::DeviceInfo;

pub(super) struct PlatformInfo;

impl DeviceInfo for PlatformInfo {
    fn operating_system(&self) -> &'static str {
        "__PLATFORM__"
    }
}
