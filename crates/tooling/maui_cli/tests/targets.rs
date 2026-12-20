#![cfg(unix)]
#![expect(
    clippy::disallowed_methods,
    reason = "exercise the installed toolchain in a child process"
)]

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
