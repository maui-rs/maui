use crate::RootView;
use maui_platform::mp_wechat;

impl mp_wechat::Page for RootView {
    fn configure(app: maui::Application) -> maui::Application {
        crate::configure(app)
    }
}

mp_wechat::entry!(RootView, crate::maui_register_plugins);
