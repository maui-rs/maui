cfg_select! {
    target_os = "macos" => {
        use maui_macros::platform_test as test;
        use runner::NativeTest;
        mod driver;
        mod macos;
        mod input;
        #[path = "../native/runner.rs"]
        mod runner;
        #[path = "../desktop/mod.rs"]
        mod desktop;

        use maui_platform::application;

        fn main() {
            runner::run();
        }
    }
    _ => { fn main() {} }
}
