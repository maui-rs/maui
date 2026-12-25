mod ui;
use ui::__VIEW__ as RootView;

include!(concat!(env!("OUT_DIR"), "/maui_plugins.rs"));

pub fn configure(app: maui::Application) -> maui::Application {
    app.with_assets(include!(concat!(env!("OUT_DIR"), "/maui_assets.rs")))
}

cfg_select! {
    all(target_arch = "wasm32", target_os = "wasi", target_env = "p1") => {
        mod mp_wechat {
            include!("../platforms/mp-wechat/wasm/lib.rs");
        }
    }
    _ => {
        use maui::{App, AppContext, TaskExt};

        include!(concat!(env!("OUT_DIR"), "/maui_window.rs"));

        pub fn launch(cx: &mut App) {
            let services = maui_services().expect("register MAUI plugins");
            cx.set_services(services);
            cx.open_window(maui_window_options(cx), |_, cx| {
                cx.new(|_| RootView::default())
            })
            .detach_and_log_err(cx);
            cx.activate(true);
        }

        #[cfg(any(target_os = "android", target_env = "ohos"))]
        maui_platform::mobile_entry!(launch, configure);
    }
}
