use super::DeviceInfo;
use maui_plugin::{Reply, host::Adapter};

pub(super) struct PlatformInfo(pub(super) Adapter);

impl DeviceInfo for PlatformInfo {
    fn operating_system(&self) -> &'static str {
        "mp-wechat"
    }

    fn device_platform(&self) -> Reply<'_, Result<String, String>> {
        Box::pin(async move {
            self.0
                .call("operatingSystem", vec![])
                .await
                .map_err(|error| error.to_string())
        })
    }
}
