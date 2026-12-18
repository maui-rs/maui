use maui_plugin::Services;
use std::rc::Rc;

__INTERFACE__

__IMPLEMENTATIONS__

pub fn register(services: &mut Services) -> Result<(), &'static str> {
    let service = implementation(services)?;
    services
        .register::<dyn DeviceInfo>(service)
        .map_err(|_| "duplicate DeviceInfo service")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn service_is_available_only_on_selected_platforms() {
        let mut services = Services::default();
        assert!(services.get::<dyn DeviceInfo>().is_none());
        if let Ok(platform) = implementation(&services) {
            register(&mut services).unwrap();
            let info = services.get::<dyn DeviceInfo>().expect("registered service");
            assert_eq!(info.operating_system(), platform.operating_system());
            assert!(register(&mut services).is_err());
        } else {
            assert!(register(&mut services).is_err());
        }
    }
}
