#![expect(
    clippy::disallowed_methods,
    reason = "exercise the installed CLI on disposable applications"
)]

use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

fn cli(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_maui"))
        .env_remove("MAUI_SDK")
        .current_dir(root)
        .args(args)
        .output()
        .unwrap()
}

fn ok(root: &Path, args: &[&str]) -> String {
    let output = cli(root, args);
    assert!(output.status.success(), "{args:?} {output:?}");
    String::from_utf8(output.stdout).unwrap()
}

fn fails(root: &Path, args: &[&str], expected: &str) {
    let output = cli(root, args);
    assert!(
        !output.status.success() && String::from_utf8_lossy(&output.stderr).contains(expected),
        "{args:?} {output:?}"
    );
}

#[test]
fn editable_hosts_share_a_single_rust_registration() {
    let temp = tempfile::tempdir().unwrap();
    ok(temp.path(), &["new", "first-app"]);
    let root = temp.path().join("first-app");
    let get = |p: &str| fs::read_to_string(root.join(p)).unwrap();
    assert!(get("src/main.rs").contains("first_app::launch"));
    let lib = get("src/lib.rs");
    assert_eq!(lib.matches("maui_services()").count(), 1);
    assert!(lib.contains("mobile_entry!(launch, configure)") && !lib.contains("main.rs"));
    for path in [
        "ios/Info.plist",
        "ios/Entitlements.plist",
        "macos/Entitlements.plist",
        "windows/AppxManifest.xml",
        "freebsd/app.desktop",
        "linux/app.desktop",
        "web/index.html",
        "mp-wechat/wasm/lib.rs",
    ] {
        assert!(root.join("platforms").join(path).is_file(), "{path}");
    }
    for file in [
        "ios/Info.plist",
        "macos/Info.plist",
        "windows/AppxManifest.xml",
        "android/app/build.gradle.kts",
        "ohos/AppScope/app.json5",
    ] {
        assert!(
            get(&format!("platforms/{file}")).contains(maui_build::DEFAULT_PROJECT_VERSION),
            "{file}"
        );
    }
    // Hvigor requires a nonzero major for local OHPM modules, even for 0.x apps.
    for module in [
        "oh-package.json5",
        "entry/oh-package.json5",
        "entry/src/main/cpp/types/libmaui_app/oh-package.json5",
    ] {
        let data = get(&format!("platforms/ohos/{module}"));
        let manifest: serde_json::Value = serde_json::from_str(&data).unwrap();
        assert_eq!(manifest["version"], "1.0.0", "{module}");
    }
    let kotlin = "platforms/android/app/src/main/kotlin/dev/maui";
    assert!(get(&format!("{kotlin}/MainActivity.kt")).contains("MainActivity : MauiActivity()"));
    assert!(!root.join(kotlin).join("MauiActivity.kt").exists());
    assert!(
        get("platforms/android/app/src/main/AndroidManifest.xml").contains("dev.maui.MainActivity")
    );
    assert!(!get("platforms/ohos/entry/src/main/ets/pages/Index.ets").contains("mauiHost.touch"));
    assert!(!root.join("platforms/macos/mod.rs").exists());
}

#[test]
fn init_restores_only_missing_files_and_preserves_dependencies() {
    let temp = tempfile::tempdir().unwrap();
    ok(temp.path(), &["new", "demo", "--platforms", "ios"]);
    let app = temp.path().join("demo");
    let manifest = app.join("Cargo.toml");
    let source = fs::read_to_string(&manifest).unwrap() + "\n# keep this comment\n";
    fs::write(&manifest, &source).unwrap();
    let plist = app.join("platforms/ios/Info.plist");
    fs::write(&plist, "user content").unwrap();
    let entitlements = app.join("platforms/ios/Entitlements.plist");
    if entitlements.exists() {
        fs::remove_file(&entitlements).unwrap();
    }
    let plan = ok(
        &app,
        &["platform", "init", "ios,android,mp-wechat", "--dry-run"],
    );
    assert!(plan.contains("Entitlements.plist"));
    assert!(!entitlements.exists() && !app.join("platforms/android").exists());
    assert_eq!(fs::read_to_string(&manifest).unwrap(), source);
    let args = ["platform", "init", "ios", "android", "mp-wechat"];
    ok(&app, &args);
    assert!(entitlements.is_file());
    assert!(
        app.join("platforms/android/app/src/main/AndroidManifest.xml")
            .is_file()
    );
    assert!(!app.join("platforms/linux").exists());
    let wasm = app.join("platforms/mp-wechat/wasm");
    assert!(!wasm.join("Cargo.toml").exists());
    assert!(
        fs::read_to_string(wasm.join("lib.rs"))
            .unwrap()
            .contains("crate::maui_register_plugins")
    );
    let first = fs::read_to_string(&manifest).unwrap();
    assert!(first.contains("# keep this comment"));
    assert_eq!(
        first.parse::<toml::Table>().unwrap()["package"]["metadata"]["maui"]["platforms"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    ok(&app, &args);
    assert_eq!(fs::read_to_string(&manifest).unwrap(), first);
    assert_eq!(fs::read_to_string(&plist).unwrap(), "user content");
    ok(temp.path(), &["new", "camera", "-t", "plugin"]);
    fails(
        &temp.path().join("camera"),
        &["platform", "init", "ios"],
        "application",
    );
}

#[cfg(unix)]
#[test]
fn platform_init_preflights_all_paths_before_writing() {
    let temp = tempfile::tempdir().unwrap();
    ok(temp.path(), &["new", "demo", "--platforms=web"]);
    let root = temp.path().join("demo");
    std::os::unix::fs::symlink(temp.path(), root.join("platforms/ios")).unwrap();
    fails(&root, &["platform", "init", "android,ios"], "symlink");
    assert!(!root.join("platforms/android").exists());
    assert!(!temp.path().join("Info.plist").exists());
}

#[test]
fn checks_permissions_on_the_enabled_implementation_only() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    ok(dir, &["new", "demo"]);
    ok(
        dir,
        &[
            "new",
            "camera",
            "-t",
            "plugin",
            "--platforms=android,ios",
            "--federated",
        ],
    );
    let root = dir.join("demo");
    let provider = dir.join("camera/platforms/android/Cargo.toml");
    let mut cargo = fs::read_to_string(&provider).unwrap();
    cargo.push_str(
        "\n[package.metadata.maui.plugin.android]\npermissions = [\"android.permission.CAMERA\"]\n",
    );
    fs::write(&provider, cargo).unwrap();
    let manifest = root.join("Cargo.toml");
    fs::write(
        &manifest,
        fs::read_to_string(&manifest).unwrap()
            + "\n[dependencies.camera]\npath = \"../camera\"\noptional = true\n",
    )
    .unwrap();
    ok(&root, &["platform", "check", "android"]);
    ok(&root, &["platform", "check", "ios", "--features=camera"]);
    let args = ["platform", "check", "android", "--features=camera"];
    let config = root.join("platforms/android/app/src/main/AndroidManifest.xml");
    let before = fs::read_to_string(&config).unwrap();
    let xml=before.replace("    <application", "    <!-- <uses-permission android:name=\"android.permission.CAMERA\" /> -->\n    <application");
    fs::write(&config, &xml).unwrap();
    fails(&root, &args, "android.permission.CAMERA");
    assert_eq!(fs::read_to_string(&config).unwrap(), xml);
    fs::write(&config, xml.replace("<!-- ", "").replace(" -->", "")).unwrap();
    ok(&root, &args);
}

#[cfg(target_os = "macos")]
#[test]
fn macos_uses_defaults_and_applies_identity_only_to_the_staged_bundle() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path();
    fs::create_dir(app.join("src")).unwrap();
    fs::write(app.join("src/main.rs"), "fn main() {}").unwrap();
    fs::write(
        app.join("Cargo.toml"),
        r#"[package]
name = "tiny"
version = "0.9.1"
edition = "2024"
[package.metadata.maui]
name = "Demo & Test"
identifier = "org.example.application"
[package.metadata.maui.target.macos]
identifier = "org.example.mac"
"#,
    )
    .unwrap();
    let build = || success_macos(app);
    build();
    assert!(!app.join("platforms").exists());
    let host = app.join("platforms/macos");
    fs::create_dir_all(&host).unwrap();
    let plist = host.join("Info.plist");
    let content = include_str!("../../maui_build/templates/macos/Info.plist")
        .replace("__NAME__", "tiny")
        .replace("</dict>", "<key>MyCustomField</key><true/></dict>");
    fs::write(&plist, &content).unwrap();
    build();
    assert_eq!(fs::read_to_string(&plist).unwrap(), content);
    let info = app.join("build/macos/tiny.app/Contents/Info.plist");
    assert!(fs::read_to_string(info).unwrap().contains("MyCustomField"));
}

#[cfg(target_os = "macos")]
fn success_macos(root: &Path) {
    let result = Command::new(env!("CARGO_BIN_EXE_maui"))
        .env("CARGO_TARGET_DIR", root.join("out"))
        .current_dir(root)
        .args(["build", "macos"])
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    for (key, expected) in [
        ("CFBundleIdentifier", "org.example.mac"),
        ("CFBundleDisplayName", "Demo & Test"),
    ] {
        let result = Command::new("plutil")
            .current_dir(root)
            .args([
                "-extract",
                key,
                "raw",
                "build/macos/tiny.app/Contents/Info.plist",
            ])
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
        assert_eq!(String::from_utf8(result.stdout).unwrap().trim(), expected);
    }
}

#[test]
fn restore_keeps_custom_android_sources_and_reports_missing_manifests() {
    let temp = tempfile::tempdir().unwrap();
    ok(temp.path(), &["new", "demo", "--platforms=android"]);
    let app = temp.path().join("demo");
    let base = app.join("platforms/android/app/src/main");
    let launcher = base.join("kotlin/dev/maui/MainActivity.kt");
    let custom = "package dev.maui\nclass MainActivity : MauiActivity()";
    fs::write(&launcher, custom).unwrap();
    let manifest = base.join("AndroidManifest.xml");
    ok(&app, &["platform", "init", "android"]);
    assert_eq!(fs::read_to_string(&launcher).unwrap(), custom);
    fs::remove_file(&manifest).unwrap();
    fails(&app, &["build", "android"], "maui platform init android");
    ok(&app, &["platform", "init", "android"]);
    assert!(
        fs::read_to_string(&manifest)
            .unwrap()
            .contains("dev.maui.MainActivity")
    );
}

#[test]
fn checks_usage_text_capabilities_and_host_permissions_across_targets() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("demo");
    ok(temp.path(), &["new", "demo"]);
    ok(
        temp.path(),
        &[
            "new",
            "location",
            "-t",
            "plugin",
            "--platforms=ios,macos,windows,ohos,mp-wechat",
        ],
    );
    let file = temp.path().join("location/Cargo.toml");
    let mut spec = fs::read_to_string(&file).unwrap();
    spec.push_str(
        r#"
[package.metadata.maui.plugin.ios]
permissions = ["NSCameraUsageDescription"]
[package.metadata.maui.plugin.macos]
entitlements = ["com.apple.security.device.camera"]
[package.metadata.maui.plugin.windows]
permissions = ["webcam"]
[package.metadata.maui.plugin.ohos]
permissions = ["ohos.permission.CAMERA"]
"#,
    );
    spec = spec.replace(
        "backend = \"typescript\"",
        "backend = \"typescript\"\npermissions = [\"scope.userLocation\",\"getLocation\"]",
    );
    fs::write(file, spec).unwrap();
    let cargo = app.join("Cargo.toml");
    fs::write(
        &cargo,
        fs::read_to_string(&cargo).unwrap() + "\n[dependencies.location]\npath = \"../location\"\n",
    )
    .unwrap();
    for (target, file, key, marker, added) in [
        (
            "ios",
            "Info.plist",
            "NSCameraUsageDescription",
            "<dict>",
            "<dict><key>NSCameraUsageDescription</key><string>Scan</string>",
        ),
        (
            "macos",
            "Entitlements.plist",
            "com.apple.security.device.camera",
            "<dict>",
            "<dict><key>com.apple.security.device.camera</key><true/>",
        ),
        (
            "windows",
            "AppxManifest.xml",
            "webcam",
            "<Capabilities>",
            "<Capabilities><DeviceCapability Name=\"webcam\"/>",
        ),
        (
            "ohos",
            "entry/src/main/module.json5",
            "ohos.permission.CAMERA",
            r#""requestPermissions":["#,
            r#""requestPermissions":[{name:'ohos.permission.CAMERA'},"#,
        ),
        (
            "mp-wechat",
            "app.json",
            "scope.userLocation",
            "{",
            r#"{"requiredPrivateInfos":["getLocation"],"permission":{"scope.userLocation":{"desc":"Locate nearby places"}},"#,
        ),
    ] {
        let args = ["platform", "check", target];
        let path = app.join("platforms").join(target).join(file);
        let new = fs::read_to_string(&path)
            .unwrap()
            .replacen(marker, added, 1);
        fails(&app, &args, key);
        if target == "ios" {
            fs::write(&path, new.replace("Scan", " ")).unwrap();
            fails(&app, &args, key);
        }
        fs::write(&path, new).unwrap();
        ok(&app, &args);
    }
}
