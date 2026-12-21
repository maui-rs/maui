#![allow(clippy::disallowed_methods, reason = "build scripts are exempt")]

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo::rustc-check-cfg=cfg(gles)");

    // `maui_renderer_metal` generates its Metal shader header from this
    // crate's sources and reads this directory as `DEP_MAUI_ROOT`.
    let manifest_dir =
        std::env::var_os("CARGO_MANIFEST_DIR").expect("Cargo sets CARGO_MANIFEST_DIR");
    println!(
        "cargo::metadata=root={}",
        std::path::Path::new(&manifest_dir).display()
    );

    // Leak detection does bookkeeping on every entity handle, so `test-support`
    // does not enable it: that feature must stay cheap enough to compile into
    // every build. CI sets `MAUI_LEAK_DETECTION`; the `leak-detection` feature
    // turns it on explicitly.
    println!("cargo::rustc-check-cfg=cfg(maui_leak_detection)");
    println!("cargo::rerun-if-env-changed=MAUI_LEAK_DETECTION");
    let requested_by_environment =
        std::env::var_os("MAUI_LEAK_DETECTION").is_some_and(|value| !value.is_empty());
    if requested_by_environment || std::env::var_os("CARGO_FEATURE_LEAK_DETECTION").is_some() {
        println!("cargo::rustc-cfg=maui_leak_detection");
    }

    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();

    // HarmonyOS uses the Linux kernel but has its own window system.
    let desktop_linux =
        target_os == "linux" && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("ohos");
    println!("cargo::rustc-check-cfg=cfg(maui_desktop_unix)");
    if desktop_linux || target_os == "freebsd" {
        println!("cargo::rustc-cfg=maui_desktop_unix");
    }

    // Hot reloading is limited to debug builds so the feature can't ship in release binaries,
    // and to the platforms whose patch transport is implemented.
    println!("cargo::rustc-check-cfg=cfg(maui_hot_reload)");
    if std::env::var_os("CARGO_FEATURE_HOT_RELOAD").is_some()
        && std::env::var_os("CARGO_CFG_DEBUG_ASSERTIONS").is_some()
        && (desktop_linux || matches!(target_os.as_str(), "macos" | "windows" | "ios"))
    {
        println!("cargo::rustc-cfg=maui_hot_reload");
    }
}
