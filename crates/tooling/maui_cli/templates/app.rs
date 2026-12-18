fn main() {
    cfg_select! {
        target_os = "wasi" => {}
        _ => {
            #[cfg(target_family = "wasm")]
            maui_platform::web_init();
            maui_platform::application()
                .with_quit_mode(maui::QuitMode::LastWindowClosed)
                .run(__IDENT__::launch);
        }
    }
}
