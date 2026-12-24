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
        ("package", "example/src/ui.rs"),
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
        for name in ["Cargo.toml", ".gitignore", "src/lib.rs", file] {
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
        vec!["new", "bad", "-t", "plugin", "--empty"],
        vec!["new", "bad", "-t", "package", "--empty"],
        vec!["new", "bad", "-t", "package", "--native"],
        vec!["new", "bad", "-t", "package", "--federated"],
        vec!["new", "bad", "-t", "package", "--platforms=ios,ios"],
        vec!["new", "bad", "--no-example"],
        vec!["new", "bad", "--org", "plain"],
        vec!["new", "bad", "--org", "com.42team"],
        vec!["new", "bad", "--org", "com..example"],
        vec!["new", "bad", "--org", "org.example/../path"],
        vec!["new", "bad", "--org", "com.x-y"],
        vec!["new", "bad", "--description", "  "],
        vec!["new", "bad", "--sample", "missing"],
        vec!["new", "bad", "--sample", "counter", "-e"],
        vec!["new", "bad", "-s", "hello_world", "-t", "plugin"],
        vec!["new", "bad", "--list-samples"],
        vec!["new", "bad", "--name=one", "--project-name=two"],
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
        "[package]\nname = \"my_app\"\nversion = \"0.9.1\"\nedition = \"2024\"\n[package.metadata.maui]\norg = \"org.notes\"\n",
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
    assert!(info.contains("org.notes.my-app"));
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
    assert!(!app.join("example").exists());
    let view = fs::read_to_string(app.join("src/ui.rs")).unwrap();
    assert!(view.contains("use maui::prelude::*;"), "{view}");
    assert!(view.contains("impl Render for Counter"), "{view}");
    assert!(view.contains("cx.listener("), "{view}");
    let page = fs::read_to_string(app.join("platforms/mp-wechat/wasm/lib.rs")).unwrap();
    assert!(page.contains("use crate::RootView;") && page.contains("crate::maui_register_plugins"));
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
    assert!(main.contains("use ui::Counter as RootView;"));
    assert!(main.contains("cx.new(|_| RootView::default())"));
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
    let release = &config["profile"]["release"];
    assert_eq!(release["lto"].as_str(), Some("thin"));
    assert_eq!(release["codegen-units"].as_integer(), Some(1));
    assert_eq!(release["strip"].as_str(), Some("symbols"));
    assert!(!config["profile"].as_table().unwrap().contains_key("dev"));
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
    assert!(settings.get("platforms").is_none());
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

#[test]
fn empty_app_keeps_the_shared_platform_entry_points() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    for args in [["new", "empty", "-e"], ["create", "other", "--empty"]] {
        success(maui(root, &args));
        let app = root.join(args[1]);
        let read = |file| fs::read_to_string(app.join(file)).unwrap();
        assert!(!app.join("example").exists());
        assert!(read("src/lib.rs").contains("use ui::AppView as RootView;"));
        assert!(read("platforms/mp-wechat/wasm/lib.rs").contains("entry!(RootView,"));
        assert!(read("src/ui.rs").contains("impl Render for AppView"));
        for file in [
            "src/main.rs",
            "src/lib.rs",
            "src/ui.rs",
            "platforms/mp-wechat/wasm/lib.rs",
        ] {
            assert!(!read(file).contains("Counter"));
        }
    }
}

#[test]
fn libraries_get_a_standalone_app_that_consumes_the_parent_crate() {
    let tmp = tempfile::tempdir().unwrap();
    for (name, kind, extra, usage) in [
        ("ui-kit", "package", &[][..], "greeting(\"MAUI\")"),
        (
            "device-info",
            "plugin",
            &[][..],
            "cx.service::<dyn DeviceInfo>()",
        ),
        (
            "device-federated",
            "plugin",
            &["--federated", "--native"][..],
            "cx.service::<dyn DeviceInfo>()",
        ),
    ] {
        let mut args = vec!["new", name, "-t", kind, "--platforms=android,mp-wechat"];
        args.extend_from_slice(extra);
        let output = maui(tmp.path(), &args);
        let instructions = String::from_utf8_lossy(&output.stdout);
        assert!(
            instructions.contains("cd example\n  maui run android"),
            "{output:?}"
        );
        success(output);
        let root = tmp.path().join(name);
        let app = root.join("example");
        let manifest = |dir: &Path| {
            fs::read_to_string(dir.join("Cargo.toml"))
                .unwrap()
                .parse::<toml::Table>()
                .unwrap()
        };
        let lib = manifest(&root);
        let example = manifest(&app);
        assert!(root.join("src/lib.rs").is_file());
        assert!(!root.join("src/main.rs").exists());
        assert!(app.join("src/main.rs").is_file() && app.join("build.rs").is_file());
        assert!(app.join(".gitignore").is_file());
        assert!(!app.join("example").exists());
        assert!(app.join("platforms/android").is_dir());
        assert!(app.join("platforms/mp-wechat/wasm/lib.rs").is_file());
        assert!(!app.join("platforms/ios").exists());
        let ui = fs::read_to_string(app.join("src/ui.rs")).unwrap();
        assert!(
            ui.contains(&format!("::{}::", name.replace('-', "_"))) && ui.contains(usage),
            "{ui}"
        );
        assert_eq!(example["package"]["publish"].as_bool(), Some(false));
        assert_eq!(example["dependencies"][name]["path"].as_str(), Some(".."));
        for dep in ["maui", "maui_platform", "maui_build"] {
            let group = if dep == "maui_build" {
                "build-dependencies"
            } else {
                "dependencies"
            };
            let path = example[group][dep]["path"].as_str().unwrap();
            assert!(app.join(path).join("Cargo.toml").is_file(), "{path}");
        }
        let metadata = &lib["package"]["metadata"]["maui"];
        assert_eq!(
            metadata["platforms"],
            example["package"]["metadata"]["maui"]["platforms"]
        );
        assert_eq!(
            metadata["platforms"].as_array().unwrap(),
            &[toml::Value::from("android"), toml::Value::from("mp-wechat")]
        );
        assert!(example["package"].get("keywords").is_none());
        assert!(example["package"]["metadata"]["maui"].get("kind").is_none());
        for args in [&["platform", "init", "ios"][..], &["build", "ios"]] {
            let output = maui(&root, args);
            assert!(!output.status.success());
            assert!(
                String::from_utf8_lossy(&output.stderr).contains("expected a MAUI application"),
                "{output:?}"
            );
        }
        if kind == "package" {
            assert!(metadata.get("plugin").is_none());
            assert!(metadata.get("org").is_none());
            assert_eq!(
                lib["package"]["keywords"].as_array().unwrap(),
                &[toml::Value::String("maui".into())]
            );
            assert!(!root.join("platforms").exists());
            assert_eq!(lib["dependencies"].as_table().unwrap().len(), 1);
            assert_eq!(
                lib["dependencies"]["maui"]["default-features"].as_bool(),
                Some(false)
            );
        } else {
            assert!(lib["package"].get("keywords").is_none());
            assert!(metadata.get("kind").is_none());
            assert!(metadata["plugin"].get("platforms").is_none());
            if extra.contains(&"--federated") {
                for target in ["android", "mp-wechat"] {
                    let provider = manifest(&root.join("platforms").join(target));
                    let config = &provider["package"]["metadata"]["maui"];
                    assert_eq!(
                        config["platforms"].as_array().unwrap(),
                        &[toml::Value::from(target)]
                    );
                    assert_eq!(config["plugin"]["implements"].as_str(), Some(name));
                    assert!(config["plugin"].get("platforms").is_none());
                }
            }
            let plan = maui(&root, &["publish", "--plan"]);
            assert!(!String::from_utf8_lossy(&plan.stdout).contains("_example"));
            success(plan);
        }
        let output = Command::new(env!("CARGO"))
            .current_dir(&app)
            .args(["metadata", "--format-version=1", "--no-deps", "--offline"])
            .output()
            .unwrap();
        let metadata: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(metadata["workspace_members"].as_array().unwrap().len(), 1);
        assert_eq!(
            Path::new(metadata["workspace_root"].as_str().unwrap())
                .canonicalize()
                .unwrap(),
            app.canonicalize().unwrap()
        );
        success(output);
    }
}

#[test]
fn examples_default_to_all_platforms_without_pinning_the_list() {
    use clap::ValueEnum;
    let tmp = tempfile::tempdir().unwrap();
    let targets = maui_build::Platform::value_variants();
    for kind in ["package", "plugin"] {
        let name = format!("demo_{kind}");
        success(maui(tmp.path(), &["create", "-t", kind, &name]));
        let root = tmp.path().join(name);
        let example = root.join("example");
        let manifest = |dir: &Path| {
            fs::read_to_string(dir.join("Cargo.toml"))
                .unwrap()
                .parse::<toml::Table>()
                .unwrap()
        };
        let parent = manifest(&root);
        let settings = &parent["package"]["metadata"]["maui"];
        if kind == "plugin" {
            let expected: Vec<_> = targets
                .iter()
                .map(|p| toml::Value::from(p.name()))
                .collect();
            assert_eq!(settings["platforms"].as_array().unwrap(), &expected);
        } else {
            assert!(settings.get("platforms").is_none());
        }
        let app = manifest(&example);
        assert!(
            app["package"]["metadata"]["maui"]
                .get("platforms")
                .is_none()
        );
        for platform in targets {
            assert!(example.join("platforms").join(platform.name()).is_dir());
        }
    }
}

#[test]
fn example_generation_can_be_skipped_without_changing_the_library() {
    let tmp = tempfile::tempdir().unwrap();
    for kind in ["package", "plugin"] {
        let name = format!("my_{kind}");
        success(maui(
            tmp.path(),
            &["new", "-t", kind, "--no-example", &name],
        ));
        let dir = tmp.path().join(name);
        let manifest = fs::read_to_string(dir.join("Cargo.toml"))
            .unwrap()
            .parse::<toml::Table>()
            .unwrap();
        let metadata = &manifest["package"]["metadata"]["maui"];
        if kind == "package" {
            assert!(metadata.as_table().unwrap().is_empty());
        } else {
            assert!(metadata["plugin"].is_table());
            assert_eq!(
                metadata["platforms"].as_array().unwrap().len(),
                <maui_build::Platform as clap::ValueEnum>::value_variants().len()
            );
        }
        assert!(dir.join("src/lib.rs").is_file());
        assert!(!dir.join("example").exists());
        assert!(dir.join(".gitignore").is_file());
    }
}

#[test]
fn a_library_can_declare_platforms_without_an_example_or_service() {
    let tmp = tempfile::tempdir().unwrap();
    success(maui(
        tmp.path(),
        &[
            "new",
            "-t",
            "package",
            "controls",
            "--no-example",
            "--platforms=web",
        ],
    ));
    let dir = tmp.path().join("controls");
    assert!(!dir.join("example").exists());
    let manifest = fs::read_to_string(dir.join("Cargo.toml"))
        .unwrap()
        .parse::<toml::Table>()
        .unwrap();
    let metadata = &manifest["package"]["metadata"]["maui"];
    assert_eq!(
        metadata["platforms"].as_array().unwrap(),
        &[toml::Value::from("web")]
    );
    assert!(metadata.get("plugin").is_none());
    assert!(manifest["dependencies"].get("maui_plugin").is_none());
    assert!(!maui(&dir, &["platform", "init", "web"]).status.success());
    assert!(!dir.join("platforms").exists());
}

fn check_gitignore(root: &Path, ignored: &[&str], included: &[&str]) {
    success(
        Command::new("git")
            .current_dir(root)
            .args(["init", "-q"])
            .output()
            .unwrap(),
    );
    let output = Command::new("git")
        .current_dir(root)
        .args([
            "-c",
            "core.excludesFile=",
            "check-ignore",
            "--no-index",
            "--",
        ])
        .args(ignored)
        .args(included)
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .collect::<Vec<_>>(),
        ignored,
        "{output:?}"
    );
    success(output);
}

#[test]
fn app_gitignore_scopes_tool_outputs_to_their_platforms() {
    let tmp = tempfile::tempdir().unwrap();
    success(maui(tmp.path(), &["new", "demo"]));
    let app = tmp.path().join("demo");
    check_gitignore(
        &app,
        &[
            "target/debug/local",
            ".cargo/credentials.toml",
            "build/app.apk",
            "build/mp-wechat/project.private.config.json",
            "build/mp-wechat/miniprogram_npm/mod/file.js",
            "platforms/android/local.properties",
            "platforms/android/.gradle/state",
            "platforms/android/app/.cxx/cache",
            "platforms/android/app/build/outputs/app.apk",
            "platforms/android/key.properties",
            "platforms/android/upload.keystore",
            "platforms/ohos/.hvigor/cache",
            "platforms/ohos/entry/build/tmp/hap",
            "platforms/ohos/oh_modules/pkg/index.ets",
            "platforms/mp-wechat/node_modules/mod/file.js",
            "signing.p12",
            "profile.p7b",
            "upload.key",
            "AuthKey_123.p8",
            "private.pem",
            ".env",
            ".env.local",
        ],
        &[
            "src/build/mod.rs",
            "src/target/mod.rs",
            "src/node_modules/mod.rs",
            "src/local.properties",
            "platforms/android/src/build/mod.rs",
            "platforms/android/app/build.gradle.kts",
            "platforms/android/gradle.properties",
            "platforms/android/oh_modules/pkg/index.ets",
            "platforms/ohos/src/build/mod.rs",
            "platforms/ohos/oh-package-lock.json5",
            "platforms/ohos/.gradle/state",
            "platforms/mp-wechat/.gitignore",
            "platforms/mp-wechat/project.config.json",
            "platforms/mp-wechat/package-lock.json",
            "platforms/mp-wechat/pages/index/index.js",
            "build.rs",
            "Cargo.lock",
            "Cargo.toml",
            ".cargo/config.toml",
            ".env.example",
        ],
    );
    assert_eq!(
        fs::read_to_string(app.join("platforms/mp-wechat/.gitignore"))
            .unwrap()
            .trim(),
        "/node_modules/"
    );
}

#[test]
fn libraries_and_examples_own_their_gitignore_rules() {
    let tmp = tempfile::tempdir().unwrap();
    for kind in ["package", "plugin"] {
        success(maui(
            tmp.path(),
            &["new", kind, "-t", kind, "--platforms=android,ios,mp-wechat"],
        ));
        let root = tmp.path().join(kind);
        check_gitignore(
            &root,
            &[
                "target/debug/lib",
                ".cargo/credentials",
                "example/build/mp-wechat/app.js",
                "example/target/debug/app",
                "example/.DS_Store",
                "example/platforms/android/.gradle/cache",
                "example/platforms/mp-wechat/node_modules/typescript/bin/tsc",
            ],
            &[
                "build/mod.rs",
                "platforms/android/.gradle/cache",
                "platforms/ios/.build/debug/a",
                "platforms/mp-wechat/index.ts",
                "src/node_modules/mod.rs",
                "Cargo.lock",
                "example/Cargo.lock",
                "example/.cargo/config.toml",
                "example/assets/icon.png",
                "example/platforms/android/app/build.gradle.kts",
                "example/platforms/mp-wechat/project.config.json",
            ],
        );
        assert!(!root.join("platforms/ios/.gitignore").exists());
        assert!(!root.join("example/platforms/ohos").exists());
    }
}

#[test]
fn only_swift_plugin_packages_ignore_swift_build_products() {
    let tmp = tempfile::tempdir().unwrap();
    for name in ["single", "federated"] {
        let mut args = vec![
            "new",
            name,
            "-t",
            "plugin",
            "--platforms=ios,android",
            "--native",
            "--no-example",
        ];
        if name == "federated" {
            args.push("--federated");
        }
        success(maui(tmp.path(), &args));
        check_gitignore(
            &tmp.path().join(name),
            &[
                "platforms/ios/.build/debug/a",
                "platforms/ios/.swiftpm/workspace-state.json",
                "platforms/ios/xcuserdata/user.xcuserdatad",
            ],
            &[
                "platforms/ios/Package.swift",
                "platforms/ios/Package.resolved",
                "platforms/ios/Sources/DeviceInfo.swift",
                "platforms/android/PlatformPlugin.kt",
                "src/.build/mod.rs",
            ],
        );
    }
}

#[test]
fn bundled_app_samples_are_discoverable_offline() {
    let tmp = tempfile::tempdir().unwrap();
    let list = maui(tmp.path(), &["new", "--list-samples"]);
    let names = String::from_utf8_lossy(&list.stdout);
    assert!(list.status.success(), "{list:?}");
    assert!(tmp.path().read_dir().unwrap().next().is_none());
    for (sample, marker) in [
        ("counter", "impl Render for Counter"),
        ("hello_world", "Hello, world!"),
        ("uniform_list", "uniform_list("),
    ] {
        assert!(names.lines().any(|line| line.starts_with(sample)));
        success(maui(
            tmp.path(),
            &["create", sample, "-s", sample, "--platform=web"],
        ));
        let root = tmp.path().join(sample);
        assert!(
            fs::read_to_string(root.join("src/ui.rs"))
                .unwrap()
                .contains(marker)
        );
        assert!(root.join("platforms/web/index.html").is_file());
        assert!(!root.join("platforms/android").exists());
    }
}

#[test]
fn library_descriptions_and_example_organization_stay_separate() {
    let temp = tempfile::tempdir().unwrap();
    let description = r#"Widgets for "notes" \ 工具"#;
    for kind in ["package", "plugin"] {
        let name = format!("notes_{kind}");
        success(maui(
            temp.path(),
            &[
                "new",
                &name,
                "-t",
                kind,
                "--org",
                "dev.notes",
                "--description",
                description,
                "--platform",
                "ios",
            ],
        ));
        let root = temp.path().join(&name);
        let manifest = fs::read_to_string(root.join("Cargo.toml"))
            .unwrap()
            .parse::<toml::Table>()
            .unwrap();
        assert_eq!(
            manifest["package"]["description"].as_str(),
            Some(description)
        );
        assert_eq!(manifest["package"]["name"].as_str(), Some(name.as_str()));
        let settings = &manifest["package"]["metadata"]["maui"];
        assert_eq!(
            settings["platforms"].as_array().unwrap(),
            &[toml::Value::from("ios")]
        );
        if kind == "package" {
            assert!(settings.get("org").is_none());
        } else {
            assert_eq!(settings["org"].as_str(), Some("dev.notes"));
        }
        let example = root.join("example");
        let plist = fs::read_to_string(example.join("platforms/ios/Info.plist")).unwrap();
        assert!(plist.contains(&format!("dev.notes.notes-{kind}-example")));
        let app = fs::read_to_string(example.join("Cargo.toml"))
            .unwrap()
            .parse::<toml::Table>()
            .unwrap();
        assert_eq!(
            app["package"]["metadata"]["maui"]["org"].as_str(),
            Some("dev.notes")
        );
        assert!(app["package"].get("description").is_none());
    }
}
