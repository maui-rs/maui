#![expect(
    clippy::disallowed_methods,
    reason = "process tests check the final exit status and output"
)]

use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

fn maui(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_maui"))
        .current_dir(dir)
        .env_remove("MAUI_SDK")
        .args(args)
        .output()
        .unwrap()
}

fn success(output: Output) {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn new_creates_the_same_app_and_native_plugin_as_create() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    for (template, file) in [
        ("app", "src/main.rs"),
        ("plugin", "platforms/android/PlatformPlugin.kt"),
    ] {
        for command in ["create", "new"] {
            let dir = format!("{template}_{command}");
            let mut args = vec![
                command,
                &dir,
                "-t",
                template,
                "--name",
                "my_project",
                "--platforms=android,ohos",
            ];
            if template == "plugin" {
                args.push("--native");
            }
            success(maui(root, &args));
        }
        for name in ["Cargo.toml", "src/lib.rs", file] {
            let read =
                |command| fs::read(root.join(format!("{template}_{command}")).join(name)).unwrap();
            assert_eq!(read("create"), read("new"), "{template}/{name}");
        }
    }
}

#[test]
fn aliases_have_the_same_help_and_options() {
    let tmp = tempfile::tempdir().unwrap();
    for (command, alias) in [
        ("create", "new"),
        ("devices", "device"),
        ("emulators", "emulator"),
        ("plugins", "plugin"),
        ("logs", "log"),
    ] {
        let help = maui(tmp.path(), &[command, "--help"]);
        let other = maui(tmp.path(), &[alias, "--help"]);
        assert!(other.status.success(), "{alias}: {other:?}");
        assert_eq!(other.stdout, help.stdout, "{alias}");
    }
}

#[test]
fn app_uses_one_checkout_from_outside_the_workspace() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    success(maui(root, &["create", "my apps/first-app"]));
    let app = root.join("my apps/first-app");
    let file = fs::read_to_string(app.join("Cargo.toml")).unwrap();
    let manifest = file.parse::<toml::Table>().unwrap();
    assert_eq!(manifest["package"]["name"].as_str(), Some("first-app"));
    assert!(manifest.contains_key("workspace"));
    for name in ["maui", "maui_platform"] {
        let path = manifest["dependencies"][name]["path"].as_str().unwrap();
        let expected = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join(if name == "maui_platform" {
                "platforms"
            } else {
                "core"
            })
            .join(name);
        assert_eq!(
            app.join(path).canonicalize().unwrap(),
            expected.canonicalize().unwrap()
        );
    }
    assert!(
        fs::read_to_string(app.join("src/lib.rs"))
            .unwrap()
            .contains("open_window")
    );
    assert!(app.join(".cargo/config.toml").is_file());
}

#[test]
fn plugin_registers_a_service_and_its_tests_run_offline() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    success(maui(
        root,
        &["create", "--template=plugin", ".", "--name", "device_info"],
    ));
    let lib = fs::read_to_string(root.join("src/lib.rs")).unwrap();
    assert!(lib.contains("maui_plugin::Services"));
    assert!(root.join("platforms/mp-wechat/mod.rs").is_file());
    assert!(root.join("platforms/mp-wechat/index.ts").is_file());
    assert!(!root.join("src/main.rs").exists());
    let tests = Command::new(env!("CARGO"))
        .current_dir(root)
        .args(["test", "--offline", "--lib"])
        .env_remove("CARGO_TARGET_DIR")
        .output()
        .unwrap();
    assert!(
        String::from_utf8_lossy(&tests.stdout).contains("1 passed"),
        "{tests:?}"
    );
    success(tests);
}

#[test]
fn rejects_invalid_options_and_names_before_writing() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    for args in [
        vec!["create", "123bad"],
        vec!["create", "--name", "bad/name", "destination"],
        vec!["create", "maui"],
        vec!["create", "-t", "plugin", "maui-plugin"],
        vec!["create", "match"],
        vec!["create", "--sdk", "missing", "app"],
        vec!["create", "-t", "unknown", "app"],
    ] {
        assert!(!maui(root, &args).status.success(), "{args:?}");
        assert!(fs::read_dir(root).unwrap().next().is_none());
    }
}

#[test]
fn refuses_to_overwrite_existing_content() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::write(root.join("Cargo.toml"), "keep me").unwrap();
    let result = maui(root, &["create", ".", "--name", "existing"]);
    assert!(!result.status.success());
    assert_eq!(
        fs::read_to_string(root.join("Cargo.toml")).unwrap(),
        "keep me"
    );
    assert!(!root.join("src").exists());
}

#[test]
fn builds_a_plugin_from_its_own_directory() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    success(maui(root, &["create", "-t", "plugin", "device_info"]));
    let plugin = root.join("device_info");
    let output = Command::new(env!("CARGO_BIN_EXE_maui"))
        .current_dir(&plugin)
        .env_remove("CARGO_TARGET_DIR")
        .env("CARGO_NET_OFFLINE", "true")
        .args(["build", "--release"])
        .output()
        .unwrap();
    success(output);
    assert!(plugin.join("target/release/libdevice_info.rlib").is_file());
}

#[test]
fn build_propagates_cargo_errors() {
    let tmp = tempfile::tempdir().unwrap();
    let result = maui(tmp.path(), &["build"]);
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("Cargo.toml"));
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
#[test]
#[ignore = "requires Xcode and the aarch64-apple-ios-sim Rust target"]
fn builds_a_signed_simulator_app_in_the_cargo_target_directory() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    // Keep the fixture independent of MAUI's graphics and platform dependencies.
    fs::write(
        root.join("Cargo.toml"),
        "[package]\nname = \"my_app\"\nversion = \"0.9.1\"\nedition = \"2024\"\n",
    )
    .unwrap();
    fs::create_dir(root.join("src")).unwrap();
    fs::write(root.join("src/main.rs"), "fn main() {}").unwrap();
    let target = root.join("custom target");
    success(
        Command::new(env!("CARGO_BIN_EXE_maui"))
            .current_dir(root)
            .env("CARGO_TARGET_DIR", &target)
            .env("IPHONEOS_DEPLOYMENT_TARGET", "16.0")
            .env("CARGO_NET_OFFLINE", "true")
            .args(["build", "ios"])
            .output()
            .unwrap(),
    );
    let bundle = target.join("aarch64-apple-ios-sim/debug/my_app.app");
    assert!(bundle.join("my_app").is_file());
    let info = fs::read_to_string(bundle.join("Info.plist")).unwrap();
    assert!(info.contains("dev.maui.my-app"));
    assert!(info.contains("<string>16.0</string>"));
    success(
        Command::new("codesign")
            .arg("--verify")
            .arg(&bundle)
            .output()
            .unwrap(),
    );
}

#[test]
fn one_ui_import_for_window_and_mini_program() {
    let tmp = tempfile::tempdir().unwrap();
    success(maui(
        tmp.path(),
        &["new", "shared", "--platforms=mp-wechat,web"],
    ));
    let app = tmp.path().join("shared");
    let view = fs::read_to_string(app.join("src/ui.rs")).unwrap();
    assert!(view.contains("use maui::prelude::*;"), "{view}");
    assert!(view.contains("impl Render for Counter"), "{view}");
    assert!(view.contains("cx.listener("), "{view}");
    let page = fs::read_to_string(app.join("platforms/mp-wechat/wasm/lib.rs")).unwrap();
    assert!(page.contains("use crate::ui;") && page.contains("crate::maui_register_plugins"));
    assert!(!page.contains("impl Render") && !page.contains("no_std"));
    {
        let manifest = fs::read_to_string(app.join("Cargo.toml"))
            .unwrap()
            .parse::<toml::Table>()
            .unwrap();
        let deps = manifest["dependencies"].as_table().unwrap();
        assert!(deps.contains_key("maui"));
        assert!(!deps.contains_key("maui_widgets"));
        assert!(!deps.contains_key("maui_rendering"));
    }
    let main = fs::read_to_string(app.join("src/lib.rs")).unwrap();
    assert!(main.contains("cx.new(|_| ui::Counter::default())"));
    let markup =
        fs::read_to_string(app.join("platforms/mp-wechat/pages/index/index.wxml")).unwrap();
    assert!(markup.contains("{{canvas2d}}"));
    assert!(markup.contains("type=\"webgl\"") && markup.contains("onMauiEdit"));
}

#[test]
fn apps_keep_platform_sources_and_defaults_in_one_place() {
    let tmp = tempfile::tempdir().unwrap();
    success(maui(tmp.path(), &["new", "sample"]));
    let app = tmp.path().join("sample");
    for platform in [
        "ios",
        "tvos",
        "watchos",
        "macos",
        "windows",
        "linux",
        "freebsd",
        "web",
        "android",
        "ohos",
        "mp-wechat",
    ] {
        assert!(app.join("platforms").join(platform).is_dir(), "{platform}");
        assert!(!app.join(platform).exists());
    }
    let manifest = fs::read_to_string(app.join("Cargo.toml")).unwrap();
    let tv = fs::read_to_string(app.join("platforms/tvos/Info.plist")).unwrap();
    assert!(tv.contains("UIApplicationSceneManifest"));
    assert!(tv.contains("MAUITVSceneDelegate"));
    let watch = fs::read_to_string(app.join("platforms/watchos/Info.plist")).unwrap();
    assert!(watch.contains("WKWatchOnly"));
    assert!(!manifest.contains("default-features"));
    let config = manifest.parse::<toml::Table>().unwrap();
    assert!(config.get("features").and_then(|f| f.get("http")).is_none());
    assert!(
        config["dependencies"]["maui"]["features"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f.as_str() == Some("plugins"))
    );
    let android =
        fs::read_to_string(app.join("platforms/android/app/src/main/AndroidManifest.xml")).unwrap();
    assert!(android.contains(r#"<uses-permission android:name="android.permission.INTERNET" />"#));
    let ohos: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(app.join("platforms/ohos/entry/src/main/module.json5")).unwrap(),
    )
    .unwrap();
    assert!(
        ohos["module"]["requestPermissions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["name"] == "ohos.permission.INTERNET")
    );
    let settings = &config["package"]["metadata"]["maui"];
    assert_eq!(settings["window"]["width"].as_integer(), Some(500));
    assert!(app.join(settings["icon"].as_str().unwrap()).is_file());
    assert!(
        !fs::read_to_string(app.join("src/lib.rs"))
            .unwrap()
            .contains("500.")
    );
    assert!(!app.join("platforms/mp-wechat/wasm/Cargo.toml").exists());
    fs::write(
        app.join("Cargo.toml"),
        manifest.replace("width = 500", "width = 0"),
    )
    .unwrap();
    let out = maui(&app, &["build", "macos"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("window.width"));
}

#[test]
fn tv_and_watch_plugins_have_independent_native_targets() {
    let temp = tempfile::tempdir().unwrap();
    success(maui(
        temp.path(),
        &[
            "new",
            "motion",
            "-t",
            "plugin",
            "--native",
            "--platforms",
            "watchos,tvos,ohos",
        ],
    ));
    let root = temp.path().join("motion");
    let manifest = fs::read_to_string(root.join("Cargo.toml")).unwrap();
    let build = fs::read_to_string(root.join("build.rs")).unwrap();
    for os in ["tvos", "watchos"] {
        assert!(manifest.contains(&format!("[package.metadata.maui.plugin.{os}]")));
        assert!(
            root.join("platforms")
                .join(os)
                .join("Package.swift")
                .is_file()
        );
        assert!(build.contains(&format!("aarch64-apple-{os}-sim")));
    }
    assert!(!build.contains("apple-ios"));
    assert!(!root.join("platforms/ios").exists());
    assert!(manifest.contains("[package.metadata.maui.plugin.ohos]"));
    let result = maui(temp.path(), &["build", "watchos", "--wearable"]);
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("--wearable requires ohos"));
}
