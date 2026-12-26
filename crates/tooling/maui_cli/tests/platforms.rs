#![expect(
    clippy::disallowed_methods,
    reason = "run the CLI in isolated temporary projects"
)]
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

fn run(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_maui"))
        .args(args)
        .env_remove("MAUI_SDK")
        .env_remove("CARGO_TARGET_DIR")
        .env("CARGO_NET_OFFLINE", "true")
        .current_dir(dir)
        .output()
        .unwrap()
}
fn ok(dir: &Path, args: &[&str]) -> String {
    let output = run(dir, args);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

mod support;
use support::offline_app;

fn report(app: &Path, platform: &str) -> serde_json::Value {
    serde_json::from_str(&ok(app, &["plugin", "--platform", platform, "--json"])).unwrap()
}

#[test]
fn inspection_keeps_inactive_plugins_but_export_obeys_cargo() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    ok(
        root,
        &[
            "new",
            "-t",
            "plugin",
            "--native",
            "--platforms=ios,android,ohos",
            "phone",
        ],
    );
    let app = root.join("app");
    fs::create_dir(&app).unwrap();
    fs::write(app.join("lib.rs"), "").unwrap();
    fs::write(
        app.join("Cargo.toml"),
        r#"
[package]
name = "app"
version = "0.9.1"
edition = "2024"
[lib]
path = "lib.rs"
[target.'cfg(target_os = "ios")'.dependencies]
renamed = { package = "phone", path = "../phone" }
[workspace]
"#,
    )
    .unwrap();
    let windows = report(&app, "windows");
    assert_eq!(windows[0]["status"], "unsupported");
    assert_eq!(windows[0]["dependency"], "renamed");
    assert_eq!(report(&app, "ios")[0]["status"], "supported");
    assert_eq!(report(&app, "android")[0]["status"], "excluded");
    let matrix = ok(&app, &["plugins"]);
    assert!(
        matrix.contains("windows") && matrix.contains("android") && matrix.contains("excluded")
    );
    assert!(
        !run(
            &app,
            &["plugins", "--platform", "android", "--export", "android"]
        )
        .status
        .success()
    );
    assert!(!app.join("android").exists());
}

#[test]
fn plugin_metadata_infers_standard_adapters_and_respects_explicit_settings() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    ok(
        root,
        &[
            "new",
            "-t",
            "plugin",
            "--native",
            "--platforms=ios,android,mp-wechat",
            "phone",
        ],
    );
    let plugin = root.join("phone");
    let path = plugin.join("Cargo.toml");
    let source = fs::read_to_string(&path).unwrap();
    assert!(!source.contains("keywords"));
    assert!(!source.contains("backend") && !source.contains("entry ="));
    let original = source.parse::<toml::Table>().unwrap();
    let write = |metadata: &str| {
        let mut manifest = original.clone();
        let mut maui = metadata.parse::<toml::Table>().unwrap();
        maui.entry("plugin")
            .or_insert_with(|| toml::Value::Table(toml::Table::new()));
        manifest["package"]["metadata"]["maui"] = toml::Value::Table(maui);
        fs::write(&path, toml::to_string(&manifest).unwrap()).unwrap();
    };
    write("[plugin]");
    let defaults = &report(&plugin, "android")[0]["platforms"];
    assert_eq!(
        defaults.as_object().unwrap().len(),
        <maui_build::Platform as clap::ValueEnum>::value_variants().len()
    );
    assert_eq!(defaults["android"]["backend"], "kotlin");
    assert_eq!(defaults["android"]["namespace"], "rs.maui.phone");
    assert_eq!(defaults["ios"]["backend"], "swiftpm");
    assert_eq!(defaults["macos"]["backend"], "rust");
    assert_eq!(defaults["ohos"]["backend"], "rust");
    assert_eq!(defaults["mp-wechat"]["backend"], "typescript");
    fs::rename(plugin.join("platforms/ios"), plugin.join("platforms/apple")).unwrap();
    fs::create_dir(plugin.join("platforms/ohos")).unwrap();
    fs::write(plugin.join("platforms/ohos/PlatformPlugin.ets"), "").unwrap();
    write("[plugin.ohos]\nview = true\ndetach = true");
    let shared = &report(&plugin, "ohos")[0]["platforms"];
    for platform in ["ios", "macos", "watchos", "tvos"] {
        assert_eq!(shared[platform]["backend"], "swiftpm");
    }
    assert_eq!(shared["ohos"]["backend"], "arkts");
    assert_eq!(shared["ohos"]["view"], true);
    assert_eq!(shared["ohos"]["detach"], true);
    assert_eq!(shared["ohos"]["entry"], "platforms/ohos/PlatformPlugin.ets");
    write(
        r#"[plugin.android]
backend = "rust"
[plugin.ios]
backend = "rust"
[plugin.ohos]
backend = "ndk"
[plugin.mp-wechat]
backend = "rust""#,
    );
    let explicit = &report(&plugin, "android")[0]["platforms"];
    for platform in ["android", "ios", "mp-wechat"] {
        assert_eq!(explicit[platform]["backend"], "rust");
        assert!(explicit[platform].get("entry").is_none());
    }
    assert_eq!(explicit["ohos"]["backend"], "ndk");
    assert!(explicit["ohos"].get("entry").is_none());
    write(
        r#"platforms = ["ios", "android", "mp-wechat"]
[plugin.ios]
min-version = "16.0"
[plugin.android]
backend = "kotlin""#,
    );
    let short = report(&plugin, "ios");
    assert_eq!(short[0]["status"], "requires 16.0");
    assert_eq!(
        short[0]["platforms"]["android"]["entry"],
        "platforms/android/PlatformPlugin.kt"
    );
    assert_eq!(
        short[0]["platforms"]["mp-wechat"]["entry"],
        "platforms/mp-wechat/index.ts"
    );
    write("[plugin]\nplatforms = ['ios']");
    assert!(!run(&plugin, &["plugins"]).status.success());
    assert!(!run(&plugin, &["publish", "--plan"]).status.success());
    for (declared, expected) in [("3.7.0", "3.7.1"), ("3.10.0", "3.10.0")] {
        write(&format!(
            "platforms = ['mp-wechat']\n[plugin.mp-wechat]\nmin-version = '{declared}'"
        ));
        let row = report(&plugin, "mp-wechat");
        assert_eq!(row[0]["platforms"]["mp-wechat"]["min-version"], expected);
        assert!(
            ok(
                &plugin,
                &[
                    "plugins",
                    "--platform",
                    "mp-wechat",
                    "--min-version",
                    "3.7.0"
                ]
            )
            .contains(&format!("requires {expected}"))
        );
    }
    for invalid in [
        "[plugin.typo]",
        "[plugin.android]\nentry = 'missing.kt'",
        "[plugin.android]\nbackend = 'rust'\nentry = 'platforms/android/PlatformPlugin.kt'",
        "platforms = ['ios']\n[plugin]\nplatforms = ['android']",
        "platforms = []",
        "platforms = ['wechat']",
        "platforms = [1]",
        "platforms = ['ios', 'ios']",
        "platforms = ['unknown']",
        "platforms = ['ios']\n[plugin.android]",
        "platforms = ['ios']\n[plugin.ios]\nbackend = 'kotlin'",
        "platforms = ['mp-wechat']\n[plugin.mp-wechat]\nentry = '../lib.rs'",
    ] {
        write(invalid);
        assert!(!run(&plugin, &["plugins"]).status.success(), "{invalid}");
    }
}

#[test]
fn a_scoped_library_never_registers_as_a_plugin() {
    let dir = tempfile::tempdir().unwrap();
    ok(
        dir.path(),
        &["new", "controls", "-t", "package", "--platforms=ios,web"],
    );
    let lib = dir.path().join("controls");
    let app = offline_app(&lib, "example");
    assert_eq!(report(&app, "ios"), serde_json::json!([]));
    assert_eq!(report(&app, "android"), serde_json::json!([]));
    let path = lib.join("Cargo.toml");
    let original = fs::read_to_string(&path).unwrap();
    fs::write(&path, original.replace("\"web\"", "\"ios\"")).unwrap();
    let output = run(&app, &["plugins"]);
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("duplicate platform ios"),
        "{output:?}"
    );
}

#[test]
fn mp_wechat_and_web_get_distinct_cargo_scopes() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    ok(
        root,
        &["new", "-t", "plugin", "--platforms=web,mp-wechat", "media"],
    );
    ok(root, &["new", "consumer", "--platforms=web,mp-wechat"]);
    let app = offline_app(root, "consumer");
    for (platform, expected, other) in [
        ("mp-wechat", "supported", "web"),
        ("web", "supported", "mp-wechat"),
    ] {
        ok(
            &app,
            &["add", "--path", "../media", "--platforms", platform],
        );
        for (target, scope) in [
            ("wasm32-wasip1", "mp-wechat"),
            ("wasm32-unknown-unknown", "web"),
        ] {
            let tree = Command::new(env!("CARGO"))
                .current_dir(&app)
                .args([
                    "tree",
                    "--offline",
                    "--target",
                    target,
                    "--depth",
                    "1",
                    "--prefix",
                    "none",
                ])
                .output()
                .unwrap();
            assert!(tree.status.success(), "{tree:?}");
            let names = String::from_utf8(tree.stdout).unwrap();
            assert_eq!(
                names.lines().any(|l| l.starts_with("media ")),
                scope == platform,
                "{names}"
            );
        }
        let rows: serde_json::Value =
            serde_json::from_str(&ok(&app, &["plugins", "--json"])).unwrap();
        let media = rows
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["name"] == "media")
            .unwrap();
        assert_eq!(media["matrix"][platform], expected);
        assert_eq!(media["matrix"][other], "excluded");
        let export = run(
            &app,
            &["plugin", "--platform", "mp-wechat", "--export", platform],
        );
        assert_eq!(
            export.status.success(),
            platform == "mp-wechat",
            "{export:?}"
        );
        assert_eq!(
            app.join(platform).join("media.ts").is_file(),
            platform == "mp-wechat"
        );
        ok(&app, &["remove", "media"]);
    }
}

#[test]
fn optional_plugins_are_visible_without_activating_or_exporting_them() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    ok(
        root,
        &[
            "new",
            "-t",
            "plugin",
            "camera",
            "--native",
            "--platforms=android",
        ],
    );
    let app = root.join("app");
    fs::create_dir(&app).unwrap();
    fs::write(app.join("lib.rs"), "").unwrap();
    fs::write(app.join("Cargo.toml"), "[package]\nname='demo'\nversion='0.9.1'\nedition='2024'\n[lib]\npath='lib.rs'\n[workspace]\n").unwrap();
    let ordinary = root.join("ordinary");
    fs::create_dir(&ordinary).unwrap();
    fs::write(ordinary.join("lib.rs"), "").unwrap();
    fs::write(ordinary.join("Cargo.toml"), "[package]\nname='ordinary'\nversion='0.9.1'\nedition='2024'\n[lib]\npath='lib.rs'\n[features]\nexample=[]\n").unwrap();
    ok(
        &app,
        &[
            "add",
            "--path",
            "../ordinary",
            "--features",
            "example",
            "--no-default-features",
        ],
    );
    ok(
        &app,
        &[
            "add",
            "--optional",
            "--rename",
            "phone",
            "--path",
            "../camera",
        ],
    );
    let rows = report(&app, "android");
    assert_eq!(rows.as_array().unwrap().len(), 1);
    assert_eq!(rows[0]["dependency"], "phone");
    assert_eq!(rows[0]["status"], "disabled");
    let args = ["plugins", "--platform", "android", "--export", "generated"];
    assert!(!run(&app, &args).status.success());
    assert!(!app.join("generated").exists());
    let enabled = ok(&app, &[args.as_slice(), &["--features", "phone"]].concat());
    assert!(enabled.contains("android: supported"));
    assert!(
        app.join("generated/src/main/kotlin/camera/PlatformPlugin.kt")
            .is_file()
    );
}

#[test]
fn add_update_remove_and_platform_restrictions_use_cargo() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    ok(root, &["new", "-t", "plugin", "device_info"]);
    ok(root, &["new", "-t", "plugin", "consumer"]);
    let app = root.join("consumer");
    let path = app.join("Cargo.toml");
    let before = fs::read_to_string(&path).unwrap();
    assert!(
        !run(
            &app,
            &["add", "--path", "../device_info", "--platforms=ios,ios"]
        )
        .status
        .success()
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), before);
    ok(
        &app,
        &[
            "add",
            "--path",
            "../device_info",
            "--platforms=android,ios,ohos",
            "--rename",
            "phone",
        ],
    );
    let manifest = fs::read_to_string(&path).unwrap();
    assert!(manifest.contains("cfg(any(") && manifest.contains("target_env = \"ohos\""));
    let status = |p| {
        let rows = report(&app, p);
        rows.as_array()
            .unwrap()
            .iter()
            .find(|r| r["dependency"] == "phone")
            .unwrap()["status"]
            .clone()
    };
    for platform in ["ios", "android", "ohos"] {
        assert_eq!(status(platform), "supported");
    }
    assert_eq!(status("windows"), "excluded");
    ok(&app, &["update", "--offline"]);
    ok(&app, &["remove", "phone"]);
    assert!(!fs::read_to_string(&path).unwrap().contains("device_info"));
    ok(&app, &["add", "--path", "../device_info"]);
    assert_eq!(report(&app, "windows").as_array().unwrap().len(), 2);
    ok(&app, &["remove", "device_info"]);
    assert_eq!(report(&app, "windows").as_array().unwrap().len(), 1);
}

#[test]
fn declares_selected_platforms_and_checks_versions() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    ok(
        root,
        &[
            "create",
            "-t",
            "plugin",
            "--platforms=ios,android,ohos,mp-wechat",
            "device_info",
        ],
    );
    let plugin = root.join("device_info");
    for p in ["ios", "android", "ohos"] {
        assert!(plugin.join(format!("platforms/{p}/mod.rs")).is_file());
    }
    assert!(plugin.join("platforms/mp-wechat/index.ts").is_file());
    assert!(!plugin.join("platforms/windows/mod.rs").exists());
    let report = ok(&plugin, &["plugins", "--platform", "ohos", "--json"]);
    let data: serde_json::Value = serde_json::from_str(&report).unwrap();
    let first = &data[0];
    assert_eq!(first["name"], "device_info");
    assert_eq!(first["status"], "supported");
    assert_eq!(first["platforms"]["ohos"]["min-version"], "22");
    assert_eq!(first["platforms"]["ohos"]["devices"]["2in1"], "22");
    let watch: serde_json::Value = serde_json::from_str(&ok(
        &plugin,
        &["plugins", "--platform", "ohos", "--wearable", "--json"],
    ))
    .unwrap();
    assert_eq!(watch[0]["status"], "supported");
    assert_eq!(watch[0]["platforms"]["ohos"]["min-version"], "20");
    assert!(
        ok(
            &plugin,
            &["plugins", "--platform", "ohos", "--min-version", "20"]
        )
        .contains("requires 22")
    );
    assert!(
        !run(&plugin, &["plugins", "--platform", "ios", "--wearable"])
            .status
            .success()
    );
    assert!(first["platforms"].get("linux").is_none());
    assert!(ok(&plugin, &["plugins", "--platform", "linux"]).contains("unsupported"));
    assert!(
        ok(
            &plugin,
            &["plugins", "--platform", "ios", "--min-version", "14.2"]
        )
        .contains("requires 15.0")
    );
    assert!(ok(&plugin, &["plugins", "--platform", "mp-wechat"]).contains("supported"));
}

#[test]
fn validates_before_writing() {
    let dir = tempfile::tempdir().unwrap();
    for args in [
        vec!["create", "--platforms=ios,ios", "app"],
        vec!["create", "-t", "plugin", "--platforms=unknown", "plugin"],
        vec!["create", "--federated", "app"],
        vec![
            "new",
            "-t",
            "plugin",
            "--federated",
            "--platforms=wechat",
            "host",
        ],
        vec!["create", "-t", "plugin", "--platforms=ios,ios", "plugin"],
    ] {
        assert!(!run(dir.path(), &args).status.success());
        assert!(fs::read_dir(dir.path()).unwrap().next().is_none());
    }
}

#[test]
fn federated_plugin_keeps_the_api_but_skips_unrelated_implementations() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    ok(
        root,
        &[
            "new",
            "-t",
            "plugin",
            "phone-info",
            "--native",
            "--federated",
            "--platforms=android,ios,ohos,mp-wechat",
        ],
    );
    let plugin = root.join("phone-info");
    assert!(plugin.join("api/src/lib.rs").exists());
    assert!(plugin.join("platforms/ios/build.rs").exists());
    assert!(plugin.join("platforms/ios/Package.swift").is_file());
    assert!(!plugin.join("build.rs").exists());
    assert!(plugin.join("platforms/mp-wechat/Cargo.toml").exists());
    assert!(plugin.join("platforms/mp-wechat/index.ts").is_file());
    assert!(plugin.join("platforms/android/PlatformPlugin.kt").is_file());
    assert!(!plugin.join("android").exists());
    let catalog = report(&plugin, "android");
    assert_eq!(catalog.as_array().unwrap().len(), 1);
    assert_eq!(
        catalog[0]["platforms"]["android"]["default-package"],
        "phone_info_android"
    );
    assert_eq!(catalog[0]["platforms"]["android"]["backend"], "kotlin");
    assert_eq!(
        catalog[0]["platforms"]["android"]["entry"],
        "PlatformPlugin.kt"
    );
    assert_eq!(
        report(&plugin, "ios")[0]["platforms"]["ios"]["backend"],
        "swiftpm"
    );
    assert_eq!(report(&plugin, "windows")[0]["status"], "unsupported");
    let mp_wechat = report(&plugin, "mp-wechat");
    assert_eq!(mp_wechat[0]["status"], "supported");
    assert_eq!(mp_wechat[0]["platforms"]["mp-wechat"]["entry"], "index.ts");
    assert_eq!(
        mp_wechat[0]["implementations"]["mp-wechat"],
        "phone_info_mp_wechat"
    );
    assert_eq!(
        mp_wechat[0]["platforms"]["mp-wechat"]["min-version"],
        "3.7.1"
    );
    ok(
        &plugin,
        &["plugins", "--platform", "android", "--export", "../export"],
    );
    assert!(
        root.join("export/src/main/kotlin/phone_info_android/PlatformPlugin.kt")
            .is_file()
    );
    for (target, selected) in [
        ("x86_64-pc-windows-msvc", None),
        ("aarch64-linux-android", Some("android")),
        ("aarch64-unknown-linux-ohos", Some("ohos")),
        ("aarch64-apple-ios-sim", Some("ios")),
        ("wasm32-wasip1", Some("mp_wechat")),
        ("wasm32-unknown-unknown", None),
    ] {
        let tree = Command::new(env!("CARGO"))
            .current_dir(&plugin)
            .args([
                "tree",
                "--offline",
                "--target",
                target,
                "--prefix",
                "none",
                "--format",
                "{p}",
            ])
            .output()
            .unwrap();
        assert!(tree.status.success(), "{tree:?}");
        let tree = String::from_utf8(tree.stdout).unwrap();
        assert!(tree.contains("phone_info_api "));
        for name in ["android", "ohos", "ios", "mp_wechat"] {
            assert_eq!(
                tree.contains(&format!("phone_info_{name} ")),
                Some(name) == selected,
                "{tree}"
            );
        }
    }
    // The excluded crate must never run its build script on a desktop host.
    fs::write(
        plugin.join("platforms/android/build.rs"),
        "fn main() { panic!(\"android build script ran\"); }",
    )
    .unwrap();
    let build = Command::new(env!("CARGO"))
        .current_dir(&plugin)
        .args(["test", "--lib", "--offline"])
        .env_remove("CARGO_TARGET_DIR")
        .output()
        .unwrap();
    assert!(build.status.success(), "{build:?}");
}

#[test]
fn native_host_exports_are_opt_in_and_never_overwrite_an_existing_host() {
    let dir = tempfile::tempdir().unwrap();
    ok(
        dir.path(),
        &[
            "create",
            "-t",
            "plugin",
            "--native",
            "--platforms=ios,android,ohos,mp-wechat",
            "phone_info",
        ],
    );
    let plugin = dir.path().join("phone_info");
    assert!(plugin.join("platforms/ios/Package.swift").is_file());
    assert!(
        fs::read_to_string(plugin.join("platforms/ohos/mod.rs"))
            .unwrap()
            .contains("OH_GetSdkApiVersion")
    );
    let kotlin = fs::read_to_string(plugin.join("platforms/android/PlatformPlugin.kt")).unwrap();
    assert_eq!(kotlin.lines().next(), Some("package rs.maui.phone_info"));
    assert!(
        fs::read_to_string(plugin.join("platforms/android/mod.rs"))
            .unwrap()
            .contains("Java_rs_maui_phone_1info_PlatformPlugin_publishLevel")
    );
    let android = ["plugins", "--platform", "android", "--export", "../android"];
    ok(&plugin, &android);
    let registry = dir.path().join("android/src/main/kotlin/MauiPlugins.kt");
    assert!(
        fs::read_to_string(&registry)
            .unwrap()
            .contains("rs.maui.phone_info.PlatformPlugin.attach()")
    );
    assert!(!run(&plugin, &android).status.success());
    assert!(registry.is_file());
    ok(
        &plugin,
        &["plugins", "--platform", "mp-wechat", "--export", "../wx"],
    );
    assert!(dir.path().join("wx/phone_info.ts").is_file());
}

// The registrant tests deliberately compile a headless fixture. Drop the
// feature forwarding entries along with the dependencies they reference.
fn registrant_manifest(path: &Path) -> String {
    // Keep the same generated registrar in the app library, without the UI.
    let lib = path.parent().unwrap().join("src/lib.rs");
    let source = fs::read_to_string(&lib).unwrap();
    let include = source
        .lines()
        .find(|line| line.contains("/maui_plugins.rs"))
        .unwrap();
    fs::write(lib, include).unwrap();
    let mut manifest = fs::read_to_string(path)
        .unwrap()
        .parse::<toml_edit::DocumentMut>()
        .unwrap();
    let deps = manifest["dependencies"].as_table_mut().unwrap();
    deps["maui"]["default-features"] = toml_edit::value(false);
    deps.remove("maui_platform");
    manifest.to_string()
}

#[test]
fn builds_real_registrant_with_renames_features_and_conflict_diagnostics() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for dep in ["device_info", "alternate", "test_only"] {
        ok(root, &["create", "-t", "plugin", dep]);
    }
    ok(root, &["create", "sample"]);
    let app = offline_app(root, "sample");
    let wrapper = root.join("wrapper");
    fs::create_dir_all(wrapper.join("src")).unwrap();
    fs::write(wrapper.join("src/lib.rs"), "pub use device_info;").unwrap();
    let library = wrapper.join("Cargo.toml");
    let plain = r#"[package]
name = "wrapper"
version = "1.0.0"
edition = "2024"
[dependencies]
device_info = { path = "../device_info" }
[workspace]
"#;
    fs::write(&library, plain).unwrap();
    // Exercise the generated build script and registrant without linking a GUI.
    let path = app.join("Cargo.toml");
    let manifest = registrant_manifest(&path).replace(
        "[dependencies]",
        r#"[features]
use-device = ["dep:phone"]
[dev-dependencies]
test_only = { path = "../test_only" }
[dependencies]
wrapper = { path = "../wrapper" }
phone = { path = "../device_info", package = "device_info", optional = true }
"#,
    );
    fs::write(&path, &manifest).unwrap();
    fs::write(
        app.join("src/main.rs"),
        r#"
use sample::maui_services;
fn main() {
    let services = maui_services().unwrap();
    assert!(!services.is_registered("test_only"));
    #[cfg(feature="use-device")]
    {
        let device = services.get::<dyn phone::DeviceInfo>().unwrap();
        assert_eq!(device.operating_system(),std::env::consts::OS);
        assert_eq!(services.registered(), &["device_info"]);
    }
    println!("{:?}", services.registered());
}
"#,
    )
    .unwrap();
    let run_default = || ok(&app, &["run", "--quiet"]).trim().to_owned();
    assert_eq!(run_default(), "[]");
    // Editing only a path dependency's metadata does not modify Cargo.lock.
    fs::write(
        &library,
        format!("{plain}\n[package.metadata.maui]\nexport-plugins = ['device_info']\n"),
    )
    .unwrap();
    assert_eq!(run_default(), r#"["device_info"]"#);
    fs::write(&library, plain).unwrap();
    assert_eq!(run_default(), "[]");
    assert_eq!(
        ok(&app, &["run", "--quiet", "--features", "use-device"]).trim(),
        r#"["device_info"]"#
    );
    let alternate = root.join("alternate/Cargo.toml");
    let alt = fs::read_to_string(&alternate).unwrap().replace(
        "[package.metadata.maui.plugin]",
        "[package.metadata.maui.plugin]\nimplements = \"device_info\"",
    );
    fs::write(&alternate, alt).unwrap();
    fs::write(
        &path,
        manifest.replace(
            "[dependencies]",
            "[dependencies]\nalternate = { path = \"../alternate\" }",
        ),
    )
    .unwrap();
    let out = run(&app, &["run", "--quiet", "--features", "use-device"]);
    assert!(!out.status.success());
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("multiple implementations of device_info"),
        "{out:?}"
    );
}

// Check a real app in isolation. Workspace tests deliberately enable extra
// decoders and renderers through dev-dependencies.
#[test]
fn generated_app_links_only_the_selected_readers_and_browser_backends() {
    let tmp = tempfile::tempdir().unwrap();
    ok(tmp.path(), &["new", "counter"]);
    let app = offline_app(tmp.path(), "counter");
    let tree = |target: &str| {
        let output = Command::new(env!("CARGO"))
            .current_dir(&app)
            .args([
                "tree",
                "--offline",
                "--target",
                target,
                "--prefix",
                "none",
                "--edges",
                "normal,no-proc-macro",
                "--format",
                "{p}|{f}",
            ])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap()
    };
    let enabled = |tree: &str, package: &str, feature: &str| {
        tree.lines().any(|line| {
            line.split_once('|').is_some_and(|(id, features)| {
                id.split_whitespace().next() == Some(package)
                    && features
                        .trim_end_matches(" (*)")
                        .split(',')
                        .any(|f| f == feature)
            })
        })
    };
    let web = "wasm32-unknown-unknown";
    for target in [
        "aarch64-apple-darwin",
        "aarch64-apple-ios",
        "aarch64-apple-tvos",
        "aarch64-apple-watchos",
        "x86_64-pc-windows-msvc",
        "x86_64-unknown-linux-gnu",
        "x86_64-unknown-freebsd",
        "aarch64-linux-android",
        "aarch64-unknown-linux-ohos",
        "wasm32-wasip1",
        web,
    ] {
        let graph = tree(target);
        for format in ["png", "jpeg", "gif", "webp"] {
            assert!(enabled(&graph, "image", format), "{target}: {format}");
        }
        for format in ["dds", "exr", "ff", "hdr", "ico", "pnm", "qoi", "tga"] {
            assert!(!enabled(&graph, "image", format), "{target}: {format}");
        }
        assert_eq!(
            enabled(&graph, "image", "bmp"),
            target.contains("windows"),
            "{target}"
        );
        assert_eq!(
            enabled(&graph, "image", "tiff"),
            target.ends_with("darwin"),
            "{target}"
        );
        assert!(!enabled(&graph, "usvg", "text"), "{target}");
        assert_eq!(enabled(&graph, "wgpu", "webgl"), target == web, "{target}");
        assert_eq!(enabled(&graph, "wgpu", "webgpu"), target == web, "{target}");
    }

    let path = app.join("Cargo.toml");
    let mut manifest = fs::read_to_string(&path)
        .unwrap()
        .parse::<toml::Table>()
        .unwrap();
    let platform = manifest["dependencies"]["maui_platform"]
        .as_table_mut()
        .unwrap();
    platform.insert("default-features".into(), false.into());
    fs::write(path, toml::to_string(&manifest).unwrap()).unwrap();
    let lean = tree(web);
    assert!(enabled(&lean, "wgpu", "webgpu"));
    assert!(!enabled(&lean, "wgpu", "webgl"));
    assert!(!lean.lines().any(|line| line.starts_with("naga ")));
}

#[test]
fn app_builds_only_selected_hosts() {
    let tmp = tempfile::tempdir().unwrap();
    let hint = ok(
        tmp.path(),
        &["create", "demo", "--platforms=android,ohos,mp-wechat"],
    );
    assert!(hint.contains("maui run android"), "{hint}");
    let root = offline_app(tmp.path(), "demo");
    for file in [
        "platforms/android/app/build.gradle.kts",
        "platforms/ohos/entry/src/main/module.json5",
        "platforms/mp-wechat/app.json",
        "src/lib.rs",
    ] {
        assert!(root.join(file).is_file(), "{file}");
    }
    assert!(!root.join("platforms/ios").exists());
    assert!(!run(&root, &["build", "ios"]).status.success());
    assert!(
        !run(&root, &["build", "android", "--format", "hap"])
            .status
            .success()
    );
    ok(&root, &["build", "mp-wechat"]);
    let output = root.join("build/mp-wechat");
    for file in [
        "app.json",
        "project.config.json",
        "pages/index/index.wxml",
        "pages/index/index.js",
    ] {
        assert!(output.join(file).is_file(), "{file}");
    }
    assert!(!output.join("node_modules").exists());
    assert!(!output.join("private.key").exists());
}

#[test]
fn mp_wechat_build_is_local_preserves_sources_and_checks_upload_credentials() {
    let tmp = tempfile::tempdir().unwrap();
    let hint = ok(tmp.path(), &["create", "mini", "--platforms=mp-wechat"]);
    assert!(hint.contains("maui build mp-wechat"), "{hint}");
    let app = offline_app(tmp.path(), "mini");
    let host = app.join("platforms/mp-wechat");
    fs::write(host.join("private.key"), "do not copy").unwrap();
    fs::write(host.join("project.private.config.json"), "private").unwrap();
    fs::write(host.join("app.js"), "App({name:'local'})").unwrap();
    let out = app.join("build/mp-wechat");
    fs::create_dir_all(&out).unwrap();
    fs::write(out.join("user.js"), "user").unwrap();
    assert!(!run(&app, &["build", "mp-wechat"]).status.success());
    assert_eq!(fs::read_to_string(out.join("user.js")).unwrap(), "user");
    fs::rename(&out, app.join("user-output")).unwrap();
    ok(&app, &["build", "mp-wechat"]);
    assert!(!out.join("private.key").exists());
    assert!(!out.join("project.private.config.json").exists());
    assert!(!out.join("ci.cjs").exists());
    assert_eq!(
        fs::read_to_string(out.join("app.js")).unwrap(),
        "App({name:'local'})"
    );
    fs::write(host.join("app.json"), "{invalid").unwrap();
    assert!(!run(&app, &["build", "mp-wechat"]).status.success());
    assert_eq!(
        fs::read_to_string(out.join("app.js")).unwrap(),
        "App({name:'local'})"
    );
    let output = Command::new(env!("CARGO_BIN_EXE_maui"))
        .current_dir(&app)
        .env_remove("MAUI_MP_WECHAT_PRIVATE_KEY")
        .args(["upload", "mp-wechat", "--version", "1.0.0"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("MAUI_MP_WECHAT_PRIVATE_KEY"));
}

#[test]
fn launch_requires_a_compatible_device_and_format() {
    let tmp = tempfile::tempdir().unwrap();
    ok(tmp.path(), &["create", "demo"]);
    let app = offline_app(tmp.path(), "demo");
    for args in [
        &["run", "android", "--format", "aab"][..],
        &["run", "ios", "--physical"],
        &["run", "android", "--hot", "--release"],
        &["run", "ohos", "--format", "app"],
        &["run", "web", "-d", "abc"],
        &["build", "web", "--format", "ipa"],
    ] {
        assert!(!run(&app, args).status.success(), "{args:?}");
    }
}

#[test]
fn rejects_the_short_mini_program_id_and_packages_rust_and_typescript_together() {
    let dir = tempfile::tempdir().unwrap();
    for args in [
        vec!["new", "--platforms=wechat", "sample"],
        vec!["plugins", "--platform", "wechat"],
        vec!["build", "wechat"],
        vec!["build", "mp-wechat", "--format", "wechat"],
        vec!["doctor", "wechat"],
        vec!["preview", "wechat"],
    ] {
        let out = run(dir.path(), &args);
        assert_eq!(out.status.code(), Some(2), "{args:?} {out:?}");
    }
    ok(
        dir.path(),
        &[
            "new",
            "-t",
            "plugin",
            "--federated",
            "--platforms=mp-wechat",
            "chat",
        ],
    );
    let plugin = dir.path().join("chat");
    ok(
        &plugin,
        &["plugins", "--platform", "mp-wechat", "--export", "out"],
    );
    assert!(
        fs::read_to_string(plugin.join("out/index.ts"))
            .unwrap()
            .contains("plugin_chat ")
    );
    let host = plugin.join("platforms/mp-wechat");
    let list = |dir: &Path| {
        let result = Command::new(env!("CARGO"))
            .args(["package", "--list", "--offline", "--allow-dirty"])
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
        String::from_utf8(result.stdout).unwrap()
    };
    let files = list(&host);
    for path in ["index.ts", "mod.rs", "src/lib.rs"] {
        assert!(
            files.lines().any(|line| Path::new(line) == Path::new(path)),
            "{files}"
        );
    }
    assert!(
        !list(&plugin)
            .lines()
            .any(|line| Path::new(line).starts_with("platforms/mp-wechat"))
    );
}

#[test]
fn federated_defaults_and_renamed_providers_use_the_same_interface() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let host = std::env::consts::OS;
    ok(
        root,
        &[
            "new",
            "-t",
            "plugin",
            "--federated",
            &format!("--platforms={host},mp-wechat"),
            "sensor",
        ],
    );
    ok(
        root,
        &[
            "new",
            "-t",
            "plugin",
            &format!("--platforms={host},mp-wechat"),
            "alternate",
        ],
    );
    ok(root, &["new", "sample"]);
    let app = offline_app(root, "sample");
    let path = app.join("Cargo.toml");
    let manifest = registrant_manifest(&path).replace(
        "[dependencies]",
        "[dependencies]\nsensor = {path='../sensor'}",
    );
    fs::write(&path, &manifest).unwrap();
    fs::write(
        app.join("src/main.rs"),
        r#"
use sample::maui_services;
fn main() {
    let services = maui_services().unwrap();
    assert!(services.is_registered("sensor"));
    println!("{}", services.get::<dyn sensor::DeviceInfo>().unwrap().operating_system());
}
"#,
    )
    .unwrap();
    assert_eq!(ok(&app, &["run", "--quiet"]).trim(), host);
    let other = root.join("alternate");
    let dep = other.join("Cargo.toml");
    fs::write(
        &dep,
        fs::read_to_string(&dep)
            .unwrap()
            .replace(
                "[package.metadata.maui.plugin]",
                "[package.metadata.maui.plugin]\nimplements = 'sensor'",
            )
            .replace(
                "[dependencies]",
                "[dependencies]\nsensor_api = {path='../sensor/api'}",
            ),
    )
    .unwrap();
    let src = other.join("src/lib.rs");
    let lib = fs::read_to_string(&src).unwrap();
    let start = lib.find("/// Each platform").unwrap();
    let end = lib.find("cfg_select!").unwrap();
    fs::write(
        &src,
        format!(
            "{}pub use sensor_api::DeviceInfo;\n{}",
            &lib[..start],
            &lib[end..]
        ),
    )
    .unwrap();
    let implementation = other.join(format!("platforms/{host}/mod.rs"));
    fs::write(
        &implementation,
        fs::read_to_string(&implementation)
            .unwrap()
            .replace(host, "alternate"),
    )
    .unwrap();
    fs::write(
        other.join("platforms/mp-wechat/index.ts"),
        "export const chosen = true",
    )
    .unwrap();
    let both = manifest.replace(
        "[dependencies]",
        "[dependencies]\nlocal_sensor = {path='../alternate', package='alternate'}",
    );
    fs::write(&path, &both).unwrap();
    assert_eq!(ok(&app, &["run", "--quiet"]).trim(), "alternate");
    let rows = report(&app, host);
    assert_eq!(rows[0]["dependency"], "local_sensor");
    assert_eq!(rows[0]["status"], "supported");
    assert_eq!(rows[1]["status"], "overridden");
    ok(
        &app,
        &["plugins", "--platform", "mp-wechat", "--export", "out"],
    );
    assert_eq!(
        fs::read_to_string(app.join("out/sensor.ts")).unwrap(),
        "export const chosen = true"
    );
    assert_eq!(
        fs::read_to_string(app.join("out/index.ts"))
            .unwrap()
            .lines()
            .count(),
        1
    );
    fs::write(
        &path,
        format!("{both}\n[package.metadata.maui.overrides.{host}]\nsensor = 'sensor'\n"),
    )
    .unwrap();
    assert_eq!(ok(&app, &["run", "--quiet"]).trim(), host);
    fs::write(
        &path,
        format!("{both}\n[package.metadata.maui.overrides.{host}]\nsensor = 'missing'\n"),
    )
    .unwrap();
    assert!(!run(&app, &["plugins", "--platform", host]).status.success());
    fs::write(
        root.join(format!("sensor/platforms/{host}/build.rs")),
        "fn main() { panic!() }",
    )
    .unwrap();
    fs::write(
        &path,
        both.replace(
            "path='../sensor'",
            "path='../sensor',default-features=false",
        ),
    )
    .unwrap();
    assert_eq!(ok(&app, &["run", "--quiet"]).trim(), "alternate");
}

#[test]
fn plugin_workspace_versions_and_publication_order_stay_together() {
    let tmp = tempfile::tempdir().unwrap();
    ok(
        tmp.path(),
        &[
            "new",
            "-t",
            "plugin",
            "--native",
            "--federated",
            "--platforms=ios,android,mp-wechat",
            "phone",
        ],
    );
    let root = tmp.path().join("phone");
    let file = root.join("Cargo.toml");
    let original = fs::read_to_string(&file).unwrap();
    assert!(!run(&root, &["version", "invalid"]).status.success());
    assert_eq!(fs::read_to_string(&file).unwrap(), original);
    let first: toml::Table = original.parse().unwrap();
    let workspace = &first["workspace"];
    assert_eq!(workspace["package"]["version"].as_str(), Some("0.1.0"));
    let deps = &workspace["dependencies"];
    let sdk_version = concat!(">=", env!("CARGO_PKG_VERSION"));
    assert_eq!(deps["maui_plugin"]["version"].as_str(), Some(sdk_version));
    let members = ["phone_api", "phone_ios", "phone_android", "phone_mp_wechat"];
    for member in members {
        assert_eq!(deps[member]["version"].as_str(), Some(">=0.1.0"));
    }
    ok(&root, &["version", "1.2.3"]);
    let updated: toml::Table = fs::read_to_string(&file).unwrap().parse().unwrap();
    let deps = &updated["workspace"]["dependencies"];
    assert_eq!(deps["maui_plugin"]["version"].as_str(), Some(sdk_version));
    for member in members {
        assert_eq!(deps[member]["version"].as_str(), Some(">=1.2.3"));
    }
    let plan = ok(&root, &["publish", "--plan"]);
    let order = |name: &str| plan.find(&format!("{name} 1.2.3")).unwrap();
    for name in ["phone_ios", "phone_android"] {
        assert!(order("phone_api") < order(name));
        assert!(order(name) < order("phone"));
    }
    assert!(order("phone_mp_wechat") < order("phone"));
    assert!(plan.contains("publish = false"));
    let result = run(&root, &["publish", "--dry-run"]);
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("publish = false"));
    assert_eq!(report(&root, "ios")[0]["status"], "supported");
}

#[test]
fn unknown_app_platforms_are_rejected_before_export() {
    let tmp = tempfile::tempdir().unwrap();
    ok(tmp.path(), &["new", "sample", "--platforms=mp-wechat"]);
    let app = offline_app(tmp.path(), "sample");
    let manifest = app.join("Cargo.toml");
    fs::write(
        &manifest,
        fs::read_to_string(&manifest)
            .unwrap()
            .replace("[\"mp-wechat\"]", "[\"mp-wechat\", \"wechat\"]"),
    )
    .unwrap();
    let output = run(&app, &["build", "mp-wechat"]);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("wechat"));
    assert!(!app.join("build/mp-wechat").exists());
}

#[test]
fn native_and_mp_wechat_overrides_require_the_same_rust_api() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    ok(
        root,
        &[
            "new",
            "-t",
            "plugin",
            "--native",
            "--federated",
            "--platforms=android,mp-wechat",
            "phone",
        ],
    );
    ok(
        root,
        &[
            "new",
            "-t",
            "plugin",
            "--native",
            "--platforms=android,mp-wechat",
            "replacement",
        ],
    );
    let app = root.join("test_app");
    fs::create_dir(&app).unwrap();
    fs::write(app.join("lib.rs"), "").unwrap();
    let manifest = r#"[package]
name="test_app"
edition="2024"
version="0.9.1"
[lib]
path="lib.rs"
[dependencies]
phone = { path="../phone" }
alt = { path="../replacement", package="replacement" }
[workspace]
"#;
    fs::write(app.join("Cargo.toml"), manifest).unwrap();
    let dep = root.join("replacement/Cargo.toml");
    let text = fs::read_to_string(&dep).unwrap().replace(
        "[package.metadata.maui.plugin]",
        "[package.metadata.maui.plugin]\nimplements='phone'",
    );
    fs::write(&dep, &text).unwrap();
    for platform in ["android", "mp-wechat"] {
        let out = run(
            &app,
            &["plugins", "--platform", platform, "--export", "failed"],
        );
        assert!(!out.status.success());
        assert!(String::from_utf8_lossy(&out.stderr).contains("same phone_api"));
        assert!(!app.join("failed").exists());
    }
    fs::write(
        &dep,
        text.replace(
            "[dependencies]",
            "[dependencies]\nphone_api = {path='../phone/api'}",
        ),
    )
    .unwrap();
    ok(
        &app,
        &["plugins", "--platform", "android", "--export", "android"],
    );
    let reg = fs::read_to_string(app.join("android/src/main/kotlin/MauiPlugins.kt")).unwrap();
    assert!(reg.contains("rs.maui.replacement.PlatformPlugin.attach()"));
    assert!(!reg.contains("phone_android"));
    let matrix: serde_json::Value =
        serde_json::from_str(&ok(&app, &["plugins", "--json"])).unwrap();
    assert_eq!(matrix[1]["matrix"]["android"], "overridden");
    assert_eq!(matrix[0]["implementations"]["android"], "replacement");
    assert_eq!(matrix[0]["implementations"]["mp-wechat"], "replacement");
    fs::write(
        app.join("Cargo.toml"),
        format!("{manifest}\n[package.metadata.maui.overrides.android]\nphone='phone'\n"),
    )
    .unwrap();
    let selected = report(&app, "android");
    assert_eq!(selected[1]["implementations"]["android"], "phone_android");
    assert_eq!(selected[0]["status"], "overridden");
}

#[test]
fn mini_program_runs_the_same_render_view_in_separate_windows() {
    let tmp = tempfile::tempdir().unwrap();
    ok(
        tmp.path(),
        &["new", "counter_app", "--platforms=web,mp-wechat"],
    );
    let app = offline_app(tmp.path(), "counter_app");
    let host = app.join("platforms/mp-wechat");
    let old = Command::new(env!("CARGO_BIN_EXE_maui"))
        .current_dir(&app)
        .env("MAUI_MIN_VERSION", "3.7.0")
        .env_remove("MAUI_SDK")
        .args(["build", "mp-wechat"])
        .output()
        .unwrap();
    assert!(!old.status.success() && String::from_utf8_lossy(&old.stderr).contains("3.7.1"));
    let ui = app.join("src/ui.rs");
    let original = fs::read_to_string(&ui).unwrap();
    assert!(original.contains("MAUI  +  {}"));
    fs::write(
        &ui,
        original
            .replace(".size_full()", r#".size_full().child(maui::img("https://images.example/remote.png").absolute().w(px(20.)).h(px(20.)))"#)
            .replace("MAUI  +  {}", "共享界面 🐬 {}")
            .replace("+= 1", "+= 7")
            .replace("counter.increment();", r#"
                counter.increment();
                if counter.count == 7 {
                    cx.write_to_clipboard(maui::ClipboardItem::new_string("MAUI 🐬".into()));
                    let read = cx.read_from_clipboard_async();
                    cx.spawn(async move |counter, cx| {
                        let text = read.await.unwrap().unwrap().text().unwrap();
                        counter.update(cx, |counter, cx| {
                            counter.count = if text == "粘贴 🐬" { 70 } else { 99 };
                            cx.notify();
                        }).unwrap();
                    }).detach();
                }
            "#),
    )
    .unwrap();
    ok(&app, &["build", "mp-wechat"]);
    let out = app.join("build/mp-wechat");
    let config: serde_json::Value =
        serde_json::from_slice(&fs::read(out.join("project.config.json")).unwrap()).unwrap();
    assert_eq!(config["libVersion"], "3.7.1");
    assert!(!out.join("wasm").exists());
    assert!(out.join("maui/app.wasm").is_file());
    assert!(!host.join("maui/app.wasm").exists());
    let node = Command::new("node")
        .arg("-e")
        .arg(include_str!("mp-wechat.cjs"))
        .current_dir(&out)
        .output()
        .unwrap();
    assert!(node.status.success(), "{node:?}");
    let good = fs::read(out.join("maui/app.wasm")).unwrap();
    fs::write(ui, "compile_error!(\"broken shared view\");").unwrap();
    assert!(!run(&app, &["build", "mp-wechat"]).status.success());
    assert_eq!(fs::read(out.join("maui/app.wasm")).unwrap(), good);
}

#[test]
#[ignore = "requires the TypeScript compiler and wasm32-wasip1"]
fn rust_page_receives_async_plugin_replies_and_ignores_late_completion() {
    let tmp = tempfile::tempdir().unwrap();
    ok(tmp.path(), &["new", "demo", "--platforms=mp-wechat"]);
    ok(
        tmp.path(),
        &[
            "new",
            "-t",
            "plugin",
            "--federated",
            "--platforms=mp-wechat",
            "phone-info",
        ],
    );
    let app = offline_app(tmp.path(), "demo");
    ok(
        &app,
        &[
            "add",
            "--path",
            "../phone-info",
            "--rename",
            "selected",
            "--optional",
            "--platforms",
            "mp-wechat",
        ],
    );
    let adapter = tmp.path().join("phone-info/platforms/mp-wechat");
    // Exercise a packet larger than the JSON limit through the real Wasm exports.
    let implementation = adapter.join("mod.rs");
    let service = fs::read_to_string(&implementation).unwrap().replace(
        "Box::pin(async move {",
        r#"Box::pin(async move {
            let events = self.0.subscribe("changed", std::num::NonZeroUsize::MIN).unwrap();
            let data: Vec<u8> = (0..600_005).map(|i| i as u8).collect();
            let (_, reply) = self.0.transfer("echo", vec![], &data).await.unwrap();
            assert_eq!(reply, data[2..]);
            assert_eq!(events.try_recv().unwrap(), "ready");
            let (_, empty) = self.0.transfer("echo", vec![], &[]).await.unwrap();
            assert!(empty.is_empty());"#,
    );
    fs::write(implementation, service).unwrap();
    fs::write(
        adapter.join("index.ts"),
        r#"import { getLabel } from './helpers/device'
export function createPagePlugin(_page: unknown, {emit}: {emit: (topic:string, value:string) => void}) {
    return {
        echo(bytes: ArrayBuffer) {
            emit("changed", "ready")
            return new Uint8Array(bytes).subarray(2)
        },
        operatingSystem: getLabel,
        dispose() { wx.disposed() }
    }
}"#,
    )
    .unwrap();
    fs::create_dir(adapter.join("helpers")).unwrap();
    fs::write(
        adapter.join("helpers/device.ts"),
        "export function getLabel() { return wx.label() }",
    )
    .unwrap();
    let ui = app.join("src/ui.rs");
    let code = fs::read_to_string(&ui).unwrap().replace(
        "counter.increment();",
        r#"
        let info = cx.service::<dyn selected::DeviceInfo>().expect("missing registered Rust service");
        cx.spawn(async move |this, cx| {
            let delta = match info.device_platform().await {
                Ok(label) if label == "微信 ✅" => 1,
                Ok(_) => 100,
                Err(_) => 10,
            };
            this.update(cx, |counter, cx| {
                counter.count += delta;
                cx.notify();
            }).ok();
        }).detach();
"#,
    );
    fs::write(ui, code).unwrap();
    ok(
        &app,
        &["build", "mp-wechat", "--release", "--features", "selected"],
    );
    let output = app.join("build/mp-wechat/maui");
    assert!(output.join("app.wasm.br").is_file());
    assert!(!output.join("app.wasm").exists());
    let script = r#"
const assert = require('node:assert/strict')
let spec, disposed=0, aborted=0
const pending=[]
global.Page = value => {spec=value}
let wasm
global.WXWebAssembly = {instantiate: async (path, imports) => {
  const result=await WebAssembly.instantiate(require('node:zlib').brotliDecompressSync(require('fs').readFileSync(path)),imports)
  wasm=result.instance.exports
  return result
}}
const label=()=>{
    const data=new Float32Array(wasm.memory.buffer,wasm.maui_instances(),wasm.maui_count()*16)
    let label=''
    for(let i=8;i<data.length;i+=16) if(data[i]>=0) label+=String.fromCodePoint(data[i])
    return label
}
global.wx = {
  getRandomValues: ({length,success})=>success({randomValues:require('node:crypto').randomBytes(length)}),
  getAppBaseInfo:()=>({SDKVersion:'3.7.1'}),
  getWindowInfo:()=>({windowWidth:300,windowHeight:500}),
  disposed: () => { disposed++ },
  label: () => Object.assign(new Promise((resolve,reject) => pending.push({resolve,reject})), {
    abort() { aborted++ }
  }),
}
require('./pages/index/index')
const page=()=>({...spec, data:{...spec.data}, patches:[], setData(p,done){
  this.patches.push(p)
  Object.assign(this.data,p)
  done?.()
}})
function checkCounter(page, value) {
  assert.equal(label(),'MAUI+'+value)
  assert(!page.data.mauiError)
  const button=page.data.semantics.find(node=>node.role==='button')
  assert(button && button.click && button.label.endsWith(String(value)))
}
const flush=()=>new Promise(setImmediate)
async function tap(page) {
  const touch = { identifier: 1, clientX: 150, clientY: 250 }
  page.onMauiStart({touches:[touch]})
  page.onMauiEnd({changedTouches:[touch]})
  await flush()
}
;(async()=>{
  const first=page()
  await first.onLoad({})
  assert.equal(label(),'MAUI+0')
  await tap(first)
  await tap(first)
  assert.equal(pending.length,2)
  pending[1].resolve('微信 ✅')
  await flush()
  assert.equal(label(),'MAUI+1')
  pending[0].reject(new Error('denied'))
  await flush()
  assert.equal(label(),'MAUI+11')
  await tap(first)
  pending[2].resolve(123)
  await flush()
  assert.equal(label(),'MAUI+21')
  await tap(first)
  const cyclic = {}; cyclic.self = cyclic
  pending[3].resolve(cyclic)
  await flush()
  checkCounter(first,31)
  await tap(first)
  first.onUnload()
  const closedCount=first.patches.length
  first.onUnload()
  assert.equal(disposed,1)
  assert.equal(aborted,1)
  const second=page()
  await second.onLoad({})
  await tap(second)
  const liveCount=second.patches.length
  pending[4].resolve('微信 ✅')
  await flush()
  // A late reply must update neither the disposed page nor its replacement.
  assert.equal(first.patches.length,closedCount)
  assert.equal(second.patches.length,liveCount)
  checkCounter(second,0)
  pending[5].resolve('微信 ✅')
  await flush()
  checkCounter(second,1)
  assert(second.patches.length>liveCount)
  assert.equal(first.patches.length,closedCount)
  second.onUnload()
  assert.equal(disposed,2)
  assert.equal(aborted,1)
  for (const patch of [...first.patches,...second.patches]) {
    assert.deepEqual(Object.keys(patch),['semantics'])
  }
})().catch(e=>{console.error(e);process.exitCode=1})
"#;
    let out = Command::new("node")
        .args(["-e", script])
        .current_dir(app.join("build/mp-wechat"))
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
}

#[test]
fn builds_main_pages_and_subpackages_without_modifying_user_sources() {
    let tmp = tempfile::tempdir().unwrap();
    ok(tmp.path(), &["new", "shop", "--platforms=mp-wechat"]);
    let app = offline_app(tmp.path(), "shop");
    let host = app.join("platforms/mp-wechat");
    let out = app.join("build/mp-wechat");
    let manifest = host.join("app.json");
    fs::write(&manifest, r#"{"pages":["pages/index/index","about"],"subPackages":[{"root":"shop","pages":["cart/index"]}]}"#).unwrap();
    ok(&app, &["build", "mp-wechat"]);
    for (name, prefix) in [("about", "./"), ("shop/cart/index", "../../")] {
        let js = fs::read_to_string(out.join(format!("{name}.js"))).unwrap();
        assert!(js.contains(&format!("'{prefix}maui/page'")), "{js}");
        assert!(out.join(format!("{name}.wxml")).is_file());
        assert!(!host.join(format!("{name}.js")).exists());
    }
    let good = fs::read(out.join("app.json")).unwrap();
    for bad in [
        r#"{"pages":[]}"#,
        r#"{"pages":["../escaped"]}"#,
        r#"{"pages":["maui/app"]}"#,
        r#"{"pages":["pages/index/index","pages/index/index"]}"#,
        r#"{"pages":["home"], "subpackages":[{"root":"../admin","pages":["account"]}]}"#,
        r#"{"pages":["home"], "subPackages":[{"root":"pkg","pages":["../../admin"]}]}"#,
    ] {
        fs::write(&manifest, bad).unwrap();
        assert!(
            !run(&app, &["build", "mp-wechat"]).status.success(),
            "{bad}"
        );
        assert_eq!(fs::read(out.join("app.json")).unwrap(), good);
    }
}

#[test]
fn mini_program_ci_uses_the_release_export_and_propagates_errors_offline() {
    let tmp = tempfile::tempdir().unwrap();
    ok(tmp.path(), &["new", "delivery", "--platforms=mp-wechat"]);
    let app = offline_app(tmp.path(), "delivery");
    let sdk = app.join("platforms/mp-wechat/node_modules/miniprogram-ci");
    fs::create_dir_all(&sdk).unwrap();
    fs::write(sdk.join("index.js"), include_str!("mp-wechat-ci.cjs")).unwrap();
    let key = tmp.path().join("fixture.key");
    fs::write(&key, "test-only").unwrap();
    let invoke = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_maui"))
            .args(args)
            .current_dir(&app)
            .env_remove("MAUI_SDK")
            .env_remove("CARGO_TARGET_DIR")
            .env("CARGO_NET_OFFLINE", "true")
            .env("MAUI_MP_WECHAT_APPID", "wx0000000000000000")
            .env("MAUI_MP_WECHAT_PRIVATE_KEY", &key)
            .output()
            .unwrap()
    };
    let preview = invoke(&["preview", "mp-wechat"]);
    assert!(preview.status.success(), "{preview:?}");
    assert_eq!(
        fs::read_to_string(app.join("build/preview.png")).unwrap(),
        "offline preview"
    );
    let upload = invoke(&["upload", "mp-wechat", "--version", "1.2.3"]);
    assert!(upload.status.success(), "{upload:?}");
    let error = invoke(&["upload", "mp-wechat", "--version", "1.2.4"]);
    assert!(!error.status.success());
    assert!(String::from_utf8_lossy(&error.stderr).contains("offline rejection"));
    assert!(!app.join("build/mp-wechat/node_modules").exists());
}

#[test]
fn mp_wechat_requires_a_rust_service_for_single_and_federated_plugins() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    for (name, layout) in [("single", &[][..]), ("federated", &["--federated"][..])] {
        let mut args = vec!["new", "-t", "plugin", name, "--platforms=mp-wechat"];
        args.extend(layout);
        ok(root, &args);
        let plugin = root.join(name);
        let adapter = plugin.join("platforms/mp-wechat");
        assert!(
            adapter.join("mod.rs").is_file(),
            "{name} has no Rust adapter"
        );
        assert!(adapter.join("index.ts").is_file());
        let row = report(&plugin, "mp-wechat");
        assert_eq!(row[0]["status"], "supported");
        if !layout.is_empty() {
            assert!(plugin.join("api/src/lib.rs").is_file());
            assert_eq!(
                row[0]["implementations"]["mp-wechat"],
                "federated_mp_wechat"
            );
        }
    }
}

#[test]
fn mp_wechat_rejects_a_typescript_only_package_before_export() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::create_dir_all(root.join("platforms/mp-wechat")).unwrap();
    fs::create_dir(root.join("src")).unwrap();
    fs::write(root.join("src/lib.rs"), "").unwrap();
    fs::write(
        root.join("platforms/mp-wechat/index.ts"),
        "export const old = true",
    )
    .unwrap();
    fs::write(
        root.join("Cargo.toml"),
        r#"[package]
name = "old_adapter"
version = "0.9.1"
edition = "2024"
[package.metadata.maui]
platforms = ["mp-wechat"]
[package.metadata.maui.plugin]
[workspace]
"#,
    )
    .unwrap();
    for args in [
        &["plugins", "--platform", "mp-wechat", "--export", "out"][..],
        &["publish", "--plan"],
    ] {
        let result = run(root, args);
        assert!(
            !result.status.success(),
            "{args:?} accepted a TS-only package"
        );
        let error = String::from_utf8_lossy(&result.stderr);
        assert!(
            error.contains("maui_plugin") && error.contains("register"),
            "{error}"
        );
    }
    assert!(!root.join("out").exists());
}

#[test]
fn plugin_runtime_must_be_a_normal_dependency_on_the_selected_target() {
    let tmp = tempfile::tempdir().unwrap();
    ok(
        tmp.path(),
        &["new", "example", "-t", "plugin", "--platforms=android"],
    );
    let root = tmp.path().join("example");
    let path = root.join("Cargo.toml");
    let manifest = fs::read_to_string(&path).unwrap();
    for section in [
        "[dev-dependencies]",
        "[build-dependencies]",
        r#"[target.'cfg(target_os = "ios")'.dependencies]"#,
    ] {
        fs::write(&path, manifest.replace("[dependencies]", section)).unwrap();
        let output = run(&root, &["plugins", "--platform", "android"]);
        assert!(!output.status.success(), "accepted {section}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("maui_plugin"),
            "{output:?}"
        );
    }
}

#[test]
fn registration_checks_the_resolved_sdk_for_active_providers_only() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    ok(root, &["new", "app", "--platforms=android,ios"]);
    ok(
        root,
        &[
            "new",
            "-t",
            "plugin",
            "phone",
            "--federated",
            "--platforms=android,ios",
        ],
    );
    let app = offline_app(root, "app");
    let manifest = app.join("Cargo.toml");
    let original = fs::read_to_string(&manifest).unwrap();
    fs::write(
        &manifest,
        original.replace(
            "[dependencies]",
            "[dependencies]\nphone = { path = '../phone' }",
        ),
    )
    .unwrap();
    let sdk = root.join("other_sdk");
    fs::create_dir_all(sdk.join("src")).unwrap();
    fs::write(sdk.join("src/lib.rs"), "").unwrap();
    fs::write(
        sdk.join("Cargo.toml"),
        "[package]\nname='maui_plugin'\nversion='0.9.1'\nedition='2024'\n[workspace]\n",
    )
    .unwrap();
    let provider = root.join("phone/platforms/android/Cargo.toml");
    fs::write(
        &provider,
        fs::read_to_string(&provider).unwrap().replace(
            "maui_plugin.workspace = true",
            "runtime = { package='maui_plugin', path='../../../other_sdk' }",
        ),
    )
    .unwrap();
    assert_eq!(report(&app, "ios")[0]["status"], "supported");
    for args in [
        &["plugins", "--platform", "android"][..],
        &["plugins"],
        &["platform", "check", "android"],
    ] {
        let result = run(&app, args);
        let message = String::from_utf8_lossy(&result.stderr);
        assert!(!result.status.success(), "{args:?} accepted two SDKs");
        for text in [
            "maui_plugin",
            "phone_android",
            env!("CARGO_PKG_VERSION"),
            "0.9.1",
            "android",
        ] {
            assert!(message.contains(text), "{message}");
        }
    }
    fs::write(
        &manifest,
        original.replace(
            "[dependencies]",
            "[dependencies]\nother = { package='maui_plugin', path='../other_sdk' }",
        ),
    )
    .unwrap();
    let result = run(&app, &["plugins", "--platform", "android"]);
    assert!(!result.status.success());
    assert!(
        String::from_utf8_lossy(&result.stderr).contains("maui_plugin"),
        "{result:?}"
    );
}

#[test]
fn harmonyos_plugin_devices_follow_the_package_and_the_provider() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    ok(
        root,
        &[
            "new",
            "-t",
            "plugin",
            "--native",
            "--federated",
            "--platforms=ohos",
            "sensor",
        ],
    );
    ok(root, &["new", "app", "--platforms=ohos"]);
    let app = offline_app(root, "app");
    let module = app.join("platforms/ohos/entry/src/main/module.json5");
    let original = fs::read_to_string(&module).unwrap();
    assert!(original.contains("\"2in1\""));
    let manifest = app.join("Cargo.toml");
    fs::write(
        &manifest,
        fs::read_to_string(&manifest).unwrap().replace(
            "[dependencies]",
            "[dependencies]\nsensor = { path = \"../sensor\" }",
        ),
    )
    .unwrap();
    let provider = root.join("sensor/platforms/ohos/Cargo.toml");
    let source = fs::read_to_string(&provider).unwrap();
    let configure = |entry: &str| {
        fs::write(
            &provider,
            format!("{source}\n[package.metadata.maui.plugin.ohos]\n{entry}\n"),
        )
        .unwrap();
    };
    let regular = ["platform", "check", "ohos"];
    let watch = ["platform", "check", "ohos", "--wearable"];
    let watch_list = ["plugins", "--platform", "ohos", "--wearable"];
    configure(r#"devices = { phone = "22", tablet = "22", "2in1" = "23", wearable = "20" }"#);
    assert!(ok(&app, &["plugins", "--platform", "ohos"]).contains("requires 23"));
    assert!(ok(&app, &watch_list).contains("supported via sensor_ohos"));
    ok(&app, &watch);
    assert!(!run(&app, &regular).status.success());
    configure(r#"min-version = "22""#);
    ok(&app, &regular);
    assert!(ok(&app, &watch_list).contains("requires 22"));
    assert!(!run(&app, &watch).status.success());
    configure("devices = { wearable = \"20\" }\npermissions = [\"ohos.permission.CAMERA\"]");
    assert_eq!(report(&app, "ohos")[0]["status"], "unsupported");
    ok(&app, &regular);
    let missing = run(&app, &watch);
    assert!(String::from_utf8_lossy(&missing.stderr).contains("ohos.permission.CAMERA"));
    assert_eq!(fs::read_to_string(&module).unwrap(), original);
    configure(r#"devices = { phone = "22", wearable = "20" }"#);
    let mixed = report(&app, "ohos");
    assert_eq!(mixed[0]["status"], "supported");
    assert_eq!(
        mixed[0]["platforms"]["ohos"]["active-devices"],
        serde_json::json!(["phone"])
    );
    assert!(ok(&app, &watch_list).contains("supported"));
    configure(r#"devices = { "2in1" = "22" }"#);
    assert_eq!(
        report(&app, "ohos")[0]["platforms"]["ohos"]["active-devices"],
        serde_json::json!(["2in1"])
    );
    fs::write(&module, r#"{module: {deviceTypes: ["2in1"]}}"#).unwrap();
    assert_eq!(report(&app, "ohos")[0]["status"], "supported");
    assert!(ok(&app, &watch_list).contains("unsupported"));
    ok(&app, &watch);
}

#[test]
fn native_plugins_keep_their_own_namespace_in_a_different_app() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    ok(
        root,
        &[
            "new",
            "notes",
            "--org",
            "io.consumer",
            "--platform",
            "android",
        ],
    );
    let app = offline_app(root, "notes");
    for (name, org, extra, provider) in [
        ("local-time", "dev.clock", &[][..], "local_time"),
        (
            "phone_sdk",
            "io.vendor",
            &["--federated"][..],
            "phone_sdk_android",
        ),
    ] {
        let mut args = vec![
            "new",
            name,
            "-t",
            "plugin",
            "--native",
            "--org",
            org,
            "--platform",
            "android",
        ];
        args.extend_from_slice(extra);
        ok(root, &args);
        ok(&app, &["add", "--offline", "--path", &format!("../{name}")]);
        let dir = root.join(name).join("platforms/android");
        let kotlin = fs::read_to_string(dir.join("PlatformPlugin.kt")).unwrap();
        let expected = format!("package {org}.{provider}");
        assert_eq!(kotlin.lines().next(), Some(expected.as_str()));
        let symbol = format!(
            "Java_{}_{}_PlatformPlugin_publishLevel",
            org.replace('.', "_"),
            provider.replace('_', "_1")
        );
        assert!(
            fs::read_to_string(dir.join("mod.rs"))
                .unwrap()
                .contains(&symbol)
        );
    }
    ok(
        &app,
        &["plugins", "--platform", "android", "--export", "export"],
    );
    let registry = fs::read_to_string(app.join("export/src/main/kotlin/MauiPlugins.kt")).unwrap();
    let rules = fs::read_to_string(app.join("export/consumer-rules.pro")).unwrap();
    for namespace in ["dev.clock.local_time", "io.vendor.phone_sdk_android"] {
        assert!(registry.contains(&format!("{namespace}.PlatformPlugin.attach()")));
        assert!(registry.contains(&format!("{namespace}.PlatformPlugin.detach()")));
        assert!(rules.contains(&format!("-keep class {namespace}.PlatformPlugin ")));
    }
    assert!(!registry.contains("io.consumer"));
    assert!(!rules.contains("**"));
}

#[test]
fn wrappers_forward_only_exported_aliases_and_direct_registration_wins() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    ok(
        root,
        &[
            "new",
            "-t",
            "plugin",
            "--native",
            "--platforms=android",
            "probe",
        ],
    );
    for name in ["app", "wrapper"] {
        let folder = root.join(name);
        fs::create_dir_all(folder.join("src")).unwrap();
        let (dep, code) = if name == "app" {
            ("wrapper = { path = '../wrapper' }", "")
        } else {
            (
                "adapter = { package = 'probe', path = '../probe' }",
                "pub use adapter;",
            )
        };
        fs::write(folder.join("src/lib.rs"), code).unwrap();
        fs::write(folder.join("Cargo.toml"),format!("[package]\nname='{name}'\nversion='1.0.0'\nedition='2024'\n[workspace]\n[dependencies]\n{dep}\n")).unwrap();
    }
    let app = root.join("app");
    assert_eq!(report(&app, "android"), serde_json::json!([]));
    let path = root.join("wrapper/Cargo.toml");
    let manifest = fs::read_to_string(&path).unwrap();
    fs::write(
        &path,
        format!("{manifest}\n[package.metadata.maui]\nexport-plugins=['adapter']\n"),
    )
    .unwrap();
    assert_eq!(report(&app, "android")[0]["dependency"], "wrapper::adapter");
    let path = app.join("Cargo.toml");
    let manifest = fs::read_to_string(&path).unwrap();
    fs::write(
        &path,
        format!("{manifest}\nprobe = {{ path = '../probe', optional = true }}\n"),
    )
    .unwrap();
    let plugins = report(&app, "android");
    assert_eq!(plugins.as_array().unwrap().len(), 1, "{plugins}");
    assert_eq!(plugins[0]["dependency"], "wrapper::adapter");
    assert_eq!(plugins[0]["status"], "supported");
    let enabled: serde_json::Value = serde_json::from_str(&ok(
        &app,
        &[
            "plugins",
            "--platform",
            "android",
            "--features",
            "probe",
            "--json",
        ],
    ))
    .unwrap();
    assert_eq!(enabled.as_array().unwrap().len(), 1);
    assert_eq!(enabled[0]["dependency"], "probe");
    assert_eq!(enabled[0]["status"], "supported");
    fs::write(
        &path,
        format!("{manifest}\nprobe = {{ path = '../probe' }}\n"),
    )
    .unwrap();
    let plugins = report(&app, "android");
    assert_eq!(plugins.as_array().unwrap().len(), 1);
    assert_eq!(plugins[0]["dependency"], "probe");
}

#[test]
fn publish_checks_helpers_and_resources_beside_custom_entries() {
    let dir = tempfile::tempdir().unwrap();
    ok(
        dir.path(),
        &[
            "new",
            "-t",
            "plugin",
            "--native",
            "--platforms=android",
            "probe",
        ],
    );
    let plugin = dir.path().join("probe");
    let path = plugin.join("Cargo.toml");
    let mut manifest = fs::read_to_string(&path).unwrap().replace(
        "publish = false",
        r#"publish = true
exclude = ["/native/extra", "/native/assets", "/example"]"#,
    );
    manifest.push_str(
        "\n[package.metadata.maui.plugin.android]\nentry = \"native/PlatformPlugin.kt\"\n",
    );
    fs::write(path, manifest).unwrap();
    let root = plugin.join("native");
    fs::rename(plugin.join("platforms/android"), &root).unwrap();
    fs::create_dir(root.join("extra")).unwrap();
    fs::create_dir(root.join("assets")).unwrap();
    fs::write(root.join("extra/Support.java"), "class Support {}").unwrap();
    fs::write(root.join("assets/labels.dat"), [0, 255]).unwrap();
    let out = run(&plugin, &["publish", "--dry-run"]);
    let errors = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success());
    assert!(
        errors.contains("native/extra/Support.java") && errors.contains("native/assets/labels.dat"),
        "{errors}"
    );
}

#[test]
fn publish_catches_ignored_native_code_before_upload() {
    let dir = tempfile::tempdir().unwrap();
    ok(
        dir.path(),
        &[
            "new",
            "-t",
            "plugin",
            "--native",
            "--platforms=android",
            "probe",
        ],
    );
    let plugin = dir.path().join("probe");
    let path = plugin.join("Cargo.toml");
    let manifest = fs::read_to_string(&path).unwrap().replace(
        "publish = false",
        "publish = true\nexclude = [\"/platforms/android/*.kt\", \"/example\"]",
    );
    fs::write(path, manifest).unwrap();
    let out = run(&plugin, &["publish", "--dry-run"]);
    let errors = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success());
    assert!(
        errors.contains("archive omits plugin files") && errors.contains("PlatformPlugin.kt"),
        "{errors}"
    );
}
