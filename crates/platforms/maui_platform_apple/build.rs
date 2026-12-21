//! Link only the native host for the selected SDK. A consumer can build this
//! crate directly with Cargo, without importing an Xcode project.
use std::{env, path::PathBuf, process::Command};

#[expect(
    clippy::disallowed_methods,
    reason = "use Xcode tools from the selected SDK during the build"
)]
fn main() {
    let os = env::var("CARGO_CFG_TARGET_OS").unwrap();
    let sim = env::var("TARGET").unwrap().ends_with("-sim");
    let (sdk, minimum) = match (os.as_str(), sim) {
        ("tvos", false) => ("appletvos", "15.0"),
        ("tvos", true) => ("appletvsimulator", "15.0"),
        ("watchos", false) => ("watchos", "26.0"),
        ("watchos", true) => ("watchsimulator", "26.0"),
        _ => return,
    };
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let target = format!(
        "arm64-apple-{os}{minimum}{}",
        if sim { "-simulator" } else { "" }
    );
    let source = format!("src/{os}.swift");
    let query = |option: &str, extra: &[&str]| {
        let result = Command::new("xcrun")
            .args(["--sdk", sdk, option])
            .args(extra)
            .output()
            .expect("missing Xcode");
        assert!(result.status.success(), "Xcode SDK {sdk} unavailable");
        PathBuf::from(String::from_utf8(result.stdout).unwrap().trim())
    };
    let root = query("--show-sdk-path", &[]);
    let swiftc = query("--find", &["swiftc"]);
    let lib = swiftc
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("lib/swift")
        .join(sdk);
    println!("cargo:rerun-if-changed={source}");
    println!("cargo:rerun-if-changed=src/host.h");
    println!("cargo:rerun-if-changed=src/Host.swift");
    println!("cargo:rerun-if-env-changed=DEVELOPER_DIR");
    let success = Command::new(swiftc)
        .args(["-target", &target, "-sdk"])
        .arg(&root)
        .args([
            "-parse-as-library",
            "-O",
            "-whole-module-optimization",
            "-emit-library",
            "-static",
            "-module-name",
            "MauiHost",
            "-module-cache-path",
        ])
        .arg(out.join("modules"))
        .args([
            "-import-objc-header",
            "src/host.h",
            "src/Host.swift",
            &source,
            "-o",
        ])
        .arg(out.join("libMauiHost.a"))
        .status()
        .expect("could not start Swift compiler");
    assert!(success.success(), "failed to build MAUI {os} host");
    for path in [out, root.join("usr/lib/swift"), lib] {
        println!("cargo:rustc-link-search=native={}", path.display());
    }
    println!("cargo:rustc-link-lib=static=MauiHost");
    println!("cargo:rustc-link-lib=swiftCore");
}
