/// Each platform implements this interface. Consumers only need this trait.
pub trait DeviceInfo {
    fn operating_system(&self) -> &'static str;

    /// The device running the app, including the OS hosting a Mini Program.
    fn device_platform(&self) -> maui_plugin::Reply<'_, Result<String, String>> {
        Box::pin(async move { Ok(self.operating_system().to_owned()) })
    }

    /// OS major version on Apple platforms, SDK API level on Android and OpenHarmony.
    fn system_level(&self) -> Option<u32> {
        None
    }
}
