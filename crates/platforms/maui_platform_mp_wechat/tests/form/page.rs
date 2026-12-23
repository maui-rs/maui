use crate::RootView;
use maui::Context;
use maui_platform::mp_wechat::{self, Event, Host, Navigation, Page};

impl Page for RootView {
    fn event(&mut self, event: Event, host: &mut Host) {
        match event {
            Event::Loaded { query, .. } => {
                self.detail = host.route().as_str() == "catalog/detail/index";
                if let Some(name) = query["name"].as_str() {
                    self.name = name.into();
                }
            }
            Event::Reply { result, .. } => self.opened = result.is_ok(),
            Event::Shown | Event::Hidden | Event::Resized { .. } | Event::Unloaded => {}
        }
    }
}

impl RootView {
    pub(crate) fn navigate(&mut self, cx: &mut Context<Self>) {
        cx.global_mut::<Host>().navigate(if self.detail {
            Navigation::Back
        } else {
            Navigation::Push("/catalog/detail/index?name=MAUI")
        });
    }
}
mp_wechat::entry!(RootView, crate::maui_register_plugins);
