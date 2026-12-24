#![cfg(unix)]
#![expect(
    clippy::disallowed_methods,
    reason = "exercise the installed toolchain in a child process"
)]

mod support;

use std::{env, fs, os::unix::fs::PermissionsExt, path::Path, process::Command};

fn script(dir: &Path, name: &str, body: &str) {
    let file = dir.join(name);
    fs::write(&file, format!("#!/bin/sh\nset -eu\n{body}\n")).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn run_and_build_install_only_missing_rust_targets() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let app = root.join("demo");
    let cli = env!("CARGO_BIN_EXE_maui");
    assert!(
        Command::new(cli)
            .current_dir(root)
            .args(["create", "demo"])
            .env_remove("MAUI_SDK")
            .status()
            .unwrap()
            .success()
    );
    support::offline_app(root, "demo");
    // Use a private target directory for the probe. No test changes rustup's installation.
    script(
        root,
        "probe",
        r#"
if [ "$1" = "--print" ] && [ "$2" = "target-libdir" ]; then
  echo "$TOOLS/lib/$4"
else
  exec rustc "$@"
fi"#,
    );
    script(
        root,
        "installer",
        r#"
echo "$*" >> "$TOOLS/calls"
[ "$1 $2" = "target add" ]
[ -z "${FAIL_INSTALL:-}" ] || exit 13
mkdir -p "$TOOLS/lib/$3"
touch "$TOOLS/lib/$3/libcore-test.rlib" "$TOOLS/lib/$3/libstd-test.rlib"
"#,
    );
    script(root, "open", r#"echo launched >> "$TOOLS/launches""#);
    let invoke = |args: &[&str], fail: bool| {
        let mut cmd = Command::new(cli);
        cmd.current_dir(&app)
            .args(args)
            .env("TOOLS", root)
            .env("CARGO_NET_OFFLINE", "true")
            .env("RUSTC", root.join("probe"))
            .env("MAUI_RUSTUP", root.join("installer"))
            .env("MAUI_MP_WECHAT", root.join("open"))
            .env_remove("CARGO_TARGET_DIR");
        if fail {
            cmd.env("FAIL_INSTALL", "yes");
        }
        cmd.output().unwrap()
    };
    let calls = || fs::read_to_string(root.join("calls")).unwrap_or_default();
    let doctor = invoke(&["doctor", "mp-wechat"], false);
    assert!(
        String::from_utf8_lossy(&doctor.stdout).contains("[auto] wasm32-wasip1"),
        "{doctor:?}"
    );
    assert_eq!(calls(), "");
    for (verb, platform) in [("run", "mp-wechat"), ("build", "mp-wechat")] {
        let out = invoke(&[verb, platform], false);
        assert!(out.status.success(), "{out:?}");
        assert_eq!(calls(), "target add wasm32-wasip1\n");
    }
    assert_eq!(
        fs::read_to_string(root.join("launches")).unwrap(),
        "launched\n"
    );
    for (platform, target) in [
        ("android", "aarch64-linux-android"),
        ("ohos", "aarch64-unknown-linux-ohos"),
        ("web", "wasm32-unknown-unknown"),
    ] {
        let out = invoke(&["build", platform], true);
        assert!(!out.status.success());
        assert!(
            String::from_utf8_lossy(&out.stderr).contains(target),
            "{out:?}"
        );
        assert!(calls().ends_with(&format!("target add {target}\n")));
    }
    #[cfg(target_os = "macos")]
    for (os, format, target) in [
        (
            "ios",
            "app",
            if cfg!(target_arch = "x86_64") {
                "x86_64-apple-ios"
            } else {
                "aarch64-apple-ios-sim"
            },
        ),
        ("ios", "ipa", "aarch64-apple-ios"),
        ("tvos", "app", "aarch64-apple-tvos-sim"),
        ("tvos", "ipa", "aarch64-apple-tvos"),
        ("watchos", "app", "aarch64-apple-watchos-sim"),
        ("watchos", "ipa", "aarch64-apple-watchos"),
    ] {
        let out = invoke(&["build", os, "--format", format], true);
        assert!(!out.status.success());
        assert!(
            calls().ends_with(&format!("target add {target}\n")),
            "{out:?}"
        );
    }
    let before = calls();
    assert!(
        !invoke(&["build", "web", "--format", "apk"], false)
            .status
            .success()
    );
    let _ = invoke(&["doctor", "mp-wechat"], false);
    assert_eq!(calls(), before);
}

#[test]
fn run_routes_platforms_and_preserves_cargo_and_app_flags() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    script(dir, "cargo", r#"printf '%s\n' "$@""#);
    let path = env::join_paths(
        std::iter::once(dir.to_owned()).chain(env::split_paths(&env::var_os("PATH").unwrap())),
    )
    .unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_maui"))
            .current_dir(dir)
            .env("PATH", &path)
            .arg("run")
            .args(args)
            .output()
            .unwrap()
    };
    for args in [
        &["--release", "--example", "demo", "--", "-d", "abc"][..],
        &["--quiet", "--", "-d", "web"],
        &["--manifest-path", "app/Cargo.toml", "--locked"],
    ] {
        let out = run(args);
        assert!(out.status.success(), "{out:?}");
        assert_eq!(
            String::from_utf8(out.stdout).unwrap(),
            format!("run\n{}\n", args.join("\n"))
        );
    }
    for args in [
        &["-d", "macos"][..],
        &["--release", "web"],
        &["-d", "web", "--bogus"],
    ] {
        let out = run(args);
        assert!(!out.status.success(), "{args:?} {out:?}");
        assert!(out.stdout.is_empty());
    }
}

#[test]
fn device_ids_and_local_platforms_are_discoverable() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    script(
        dir,
        "adb",
        r#"if [ "$1" = devices ]; then
    printf 'List of devices attached\nemulator-5554 device product:foo model:Pixel_8 transport_id:1\nZ001 unauthorized\n'
else
    echo "$*"
fi"#,
    );
    script(dir, "hdc", r#"echo 127.0.0.1:5555"#);
    script(
        dir,
        "xcrun",
        r#"
if [ "$1" = simctl ]; then
  echo '{"devices":{"com.apple.CoreSimulator.SimRuntime.iOS-26-0":[{"name":"Phone","state":"Booted","udid":"IOS-ID"},{"name":"Other phone","state":"Shutdown","udid":"OTHER-ID"}]}}'
else
  echo '{"result":{"devices":[]}}' > "$5"
fi"#,
    );
    let invoke = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_maui"))
            .current_dir(dir)
            .env("MAUI_ADB", dir.join("adb"))
            .env("MAUI_HDC", dir.join("hdc"))
            .env("MAUI_XCRUN", dir.join("xcrun"))
            .args(args)
            .output()
            .unwrap()
    };
    let out = invoke(&["devices", "--json"]);
    assert!(out.status.success(), "{out:?}");
    let list: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).unwrap();
    for (platform, id) in [
        (env::consts::OS, env::consts::OS),
        ("web", "web"),
        ("android", "emulator-5554"),
        ("ohos", "127.0.0.1:5555"),
        ("ios", "IOS-ID"),
    ] {
        assert!(
            list.iter()
                .any(|d| d["platform"] == platform && d["id"] == id),
            "{list:?}"
        );
    }
    assert!(!list.iter().any(|d| d["id"] == "OTHER-ID"));
    let out = invoke(&["device", "web"]);
    assert!(out.status.success());
    assert!(
        String::from_utf8(out.stdout)
            .unwrap()
            .contains("Web preview")
    );
    for id in ["emulator-5554", "127.0.0.1:5555", "ios-id"] {
        let out = invoke(&["run", "-d", id]);
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("application directory"),
            "{id} {out:?}"
        );
    }
    for args in [
        &["logs", "-d", "emulator-5554"][..],
        &["log", "android", "--device-id", "emulator-5554"],
    ] {
        let out = invoke(args);
        assert!(out.status.success(), "{out:?}");
        assert_eq!(
            String::from_utf8(out.stdout).unwrap().trim(),
            "-s emulator-5554 logcat"
        );
    }
    assert!(!invoke(&["logs", "-d", "Z001"]).status.success());
    let out = invoke(&["run", "-d", "Z001"]);
    assert!(String::from_utf8_lossy(&out.stderr).contains("unauthorized"));
}

#[test]
fn browser_discovery_and_run_use_the_same_configured_executables() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    script(root, "My Edge", "touch opened");
    script(root, "My Chrome", "touch opened");
    script(root, "unrelated-sdk", "touch queried");
    let invoke = |args: &[&str], edge: &str| {
        Command::new(env!("CARGO_BIN_EXE_maui"))
            .current_dir(root)
            .env("MAUI_EDGE", root.join(edge))
            .env("MAUI_CHROME", root.join("My Chrome"))
            .env("MAUI_ADB", root.join("unrelated-sdk"))
            .env("MAUI_HDC", root.join("unrelated-sdk"))
            .env("MAUI_XCRUN", root.join("unrelated-sdk"))
            .args(args)
            .output()
            .unwrap()
    };
    let list = |edge| {
        let out = invoke(&["devices", "web", "--json"], edge);
        assert!(out.status.success(), "{out:?}");
        serde_json::from_slice::<Vec<serde_json::Value>>(&out.stdout).unwrap()
    };
    let browsers = list("My Edge");
    for id in ["edge", "chrome", "web"] {
        assert!(
            browsers
                .iter()
                .any(|d| d["id"] == id && d["platform"] == "web")
        );
    }
    assert!(!list("missing").iter().any(|d| d["id"] == "edge"));
    let err = invoke(&["run", "-d", "edge"], "missing");
    assert!(!err.status.success());
    assert!(String::from_utf8_lossy(&err.stderr).contains("MAUI_EDGE"));
    for id in ["edge", "chrome", "web-server"] {
        let out = invoke(&["run", "-d", id], "My Edge");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("application directory"),
            "{out:?}"
        );
    }
    assert!(!root.join("queried").exists() && !root.join("opened").exists());
}

#[test]
fn web_build_stages_assets_and_reuses_the_resolved_bindgen_version() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let app = root.join("demo");
    let cli = env!("CARGO_BIN_EXE_maui");
    assert!(
        Command::new(cli)
            .current_dir(root)
            .args(["new", "demo", "--platform", "web"])
            .env_remove("MAUI_SDK")
            .status()
            .unwrap()
            .success()
    );
    let page = app.join("platforms/web/index.html");
    let original = fs::read_to_string(&page).unwrap();
    let host = app.join("platforms/web");
    fs::write(host.join("extra.css"), "body{}").unwrap();
    fs::create_dir(root.join("lib")).unwrap();
    fs::write(root.join("lib/libstd-example.rlib"), "").unwrap();
    script(root, "compiler", "echo \"$TOOLS/lib\"");
    script(root, "wasm-bindgen", "echo 'wasm-bindgen 0.0.1'");
    script(
        root,
        "matching-tool",
        r#"
echo "$*" >> "$TOOLS/bindgen-args"
while [ "$1" != "--out-dir" ]; do shift; done
echo bundled > "$2/maui.js"
"#,
    );
    script(
        root,
        "cargo",
        r#"
case "$1" in
  build)
    echo "$*" >> "$TOOLS/builds"
    case " $* " in
      *" --release "*) test "$CARGO_PROFILE_RELEASE_STRIP" = none || exit 1 ;;
      *) test -z "${CARGO_PROFILE_RELEASE_STRIP-}" || exit 1 ;;
    esac
    touch app.wasm
    printf '%s\n' '{"reason":"compiler-artifact","target":{"name":"wasm_bindgen"},"package_id":"registry+test#wasm-bindgen@0.2.123"}'
    printf '{"reason":"compiler-artifact","manifest_path":"%s/Cargo.toml","executable":"%s/app.wasm"}\n' "$PWD" "$PWD"
    ;;
  install)
    echo "$*" >> "$TOOLS/installs"
    while [ "$1" != "--root" ]; do shift; done
    mkdir -p "$2/bin"
    cp "$TOOLS/matching-tool" "$2/bin/wasm-bindgen"
    ;;
  *) exit 1 ;;
esac
"#,
    );
    let invoke = |args: &[&str]| {
        Command::new(cli)
            .current_dir(&app)
            .args(["build", "web", "--locked", "--offline"])
            .args(args)
            .env_remove("MAUI_WASM_BINDGEN")
            .env_remove("CARGO_PROFILE_RELEASE_STRIP")
            .env("CARGO_HOME", root.join("cache"))
            .env("RUSTC", root.join("compiler"))
            .env(
                "PATH",
                env::join_paths(
                    std::iter::once(root.to_owned())
                        .chain(env::split_paths(&env::var_os("PATH").unwrap())),
                )
                .unwrap(),
            )
            .env("TOOLS", root)
            .output()
            .unwrap()
    };
    let output = root.join("site/nested");
    fs::create_dir_all(&output).unwrap();
    let options = ["--base-href", "/nested/", "-o", "../site/nested"];
    for _ in 0..2 {
        let out = invoke(&options);
        assert!(out.status.success(), "{out:?}");
        let html = fs::read_to_string(output.join("index.html")).unwrap();
        assert_eq!(html.matches("<base href=\"/nested/\">").count(), 1);
        assert!(output.join("maui.js").is_file() && output.join("extra.css").is_file());
        assert!(!app.join("build/web").exists());
    }
    assert_eq!(fs::read_to_string(&page).unwrap(), original);
    assert!(invoke(&[]).status.success());
    assert_eq!(
        fs::read_to_string(app.join("build/web/index.html")).unwrap(),
        original
    );
    let bindgen_args = root.join("bindgen-args");
    assert!(
        !fs::read_to_string(&bindgen_args)
            .unwrap()
            .contains("--remove-name-section")
    );
    assert!(invoke(&["--release"]).status.success());
    let calls = fs::read_to_string(bindgen_args).unwrap();
    assert!(
        calls
            .lines()
            .last()
            .unwrap()
            .split_whitespace()
            .any(|arg| arg == "--remove-name-section")
    );
    let history = fs::read_to_string(root.join("installs")).unwrap();
    assert_eq!(history.lines().count(), 1);
    assert!(history.contains("--version =0.2.123") && history.contains("--offline"));
    assert!(
        fs::read_to_string(root.join("builds"))
            .unwrap()
            .contains("--locked --offline")
    );
    fs::write(host.join("index.html"), "<body>").unwrap();
    assert!(!invoke(&options).status.success());
    assert!(output.join("index.html").is_file());
    fs::write(&page, &original).unwrap();
    assert!(!invoke(&["-o", "platforms/web"]).status.success());
    assert!(!invoke(&["-o", "../site"]).status.success());
    assert!(output.join("maui.js").is_file());
    assert_eq!(fs::read_to_string(&page).unwrap(), original);
}

#[test]
fn cargo_subcommands_preserve_flags_separators_and_exit_codes() {
    let dir = tempfile::tempdir().unwrap();
    script(dir.path(), "cargo", r#"printf '%s\n' "$@"; exit 42"#);
    let path = env::join_paths(
        std::iter::once(dir.path().to_owned())
            .chain(env::split_paths(&env::var_os("PATH").unwrap())),
    )
    .unwrap();
    for args in [
        &["test", "--", "--nocapture"][..],
        &["test", "-p", "tools", "--", "--test-threads=1"],
        &["check", "--workspace", "--all-targets", "--offline"],
        &["fmt", "--all", "--", "--check"],
        &["clippy", "--all-targets", "--", "-D", "warnings"],
        &["build", "--example", "list"],
        &["build", "--target", "wasm32-unknown-unknown"],
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_maui"))
            .args(args)
            .current_dir(dir.path())
            .env("PATH", &path)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(42), "{args:?} {out:?}");
        assert_eq!(
            String::from_utf8(out.stdout).unwrap(),
            format!("{}\n", args.join("\n"))
        );
    }
}
