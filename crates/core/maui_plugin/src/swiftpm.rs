//! SwiftPM integration for Cargo build scripts.
use std::{env, path::PathBuf, process::Command};

#[expect(
    clippy::disallowed_methods,
    reason = "Cargo build scripts invoke Xcode to build SwiftPM products"
)]
fn output(command: &mut Command) -> String {
    let result = command.output().expect("run Xcode tool");
    assert!(
        result.status.success(),
        "{command:?} failed\n{}\n{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    String::from_utf8(result.stdout)
        .expect("UTF-8 tool output")
        .trim()
        .into()
}

/// Compile a static SwiftPM product for the current Cargo target.
///
/// Pass the supported Apple platforms and paths relative to Cargo.toml.
/// SwiftPM handles package dependencies and checks its own dependency graph.
pub fn build(product: &str, packages: &[(&str, &str)]) {
    let os = env::var("CARGO_CFG_TARGET_OS").unwrap();
    let Some(&(_, package)) = packages.iter().find(|(platform, _)| *platform == os) else {
        return;
    };
    let target = env::var("TARGET").unwrap();
    let (device, simulator, minimum, key, platform) = match os.as_str() {
        "macos" => (
            "macosx",
            "macosx",
            "12.0",
            "MACOSX_DEPLOYMENT_TARGET",
            "macosx",
        ),
        "ios" => (
            "iphoneos",
            "iphonesimulator",
            "15.0",
            "IPHONEOS_DEPLOYMENT_TARGET",
            "ios",
        ),
        "tvos" => (
            "appletvos",
            "appletvsimulator",
            "15.0",
            "TVOS_DEPLOYMENT_TARGET",
            "tvos",
        ),
        "watchos" => (
            "watchos",
            "watchsimulator",
            "26.0",
            "WATCHOS_DEPLOYMENT_TARGET",
            "watchos",
        ),
        _ => panic!("unsupported SwiftPM platform {os}"),
    };
    let sim = target.ends_with("-sim") || target.starts_with("x86_64") && os != "macos";
    let (sdk, suffix) = if sim {
        (simulator, "-simulator")
    } else {
        (device, "")
    };
    println!("cargo:rerun-if-env-changed={key}");
    let deployment = env::var(key).unwrap_or_else(|_| minimum.to_owned());
    let version = format!("{platform}{deployment}");
    for name in [
        "Package.swift",
        "Package.resolved",
        "Sources",
        "Resources",
        "Plugins",
    ] {
        let path = PathBuf::from(package).join(name);
        if path.exists() {
            println!("cargo:rerun-if-changed={}", path.display());
        }
    }
    println!("cargo:rerun-if-env-changed=DEVELOPER_DIR");
    let arch = match target.split('-').next().unwrap() {
        "aarch64" => "arm64",
        other => other,
    };
    let triple = format!("{arch}-apple-{version}{suffix}");
    let sdk_path = output(Command::new("xcrun").args(["--sdk", sdk, "--show-sdk-path"]));
    let scratch = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("swift");
    let profile = if env::var("PROFILE").unwrap() == "release" {
        "release"
    } else {
        "debug"
    };
    let mut build = Command::new("xcrun");
    // Package.swift runs on the build host even when the library targets an Apple device or simulator.
    build
        .env_remove("SDKROOT")
        .args([
            "--sdk",
            "macosx",
            "swift",
            "build",
            "--package-path",
            package,
            "--scratch-path",
        ])
        .arg(&scratch)
        .args([
            "--configuration",
            profile,
            "--triple",
            &triple,
            "--sdk",
            &sdk_path,
        ]);
    output(build.arg("--product").arg(product));
    let directory = output(build.arg("--show-bin-path"));
    // The resolved library directory is authoritative. SwiftPM also leaves a
    // convenience symlink under the scratch directory after a successful build.
    let alias = scratch.join(profile);
    if alias.is_symlink() {
        std::fs::remove_file(&alias).expect("remove the SwiftPM output alias");
    }
    let swiftc = PathBuf::from(output(Command::new("xcrun").args(["--find", "swiftc"])));
    let libs = swiftc
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("lib/swift")
        .join(sdk);
    println!("cargo:rustc-link-search=native={directory}");
    println!("cargo:rustc-link-search=native={}", libs.display());
    println!("cargo:rustc-link-search=native={sdk_path}/usr/lib/swift");
    println!("cargo:rustc-link-lib=static={product}");
    println!("cargo:rustc-link-lib=framework=Foundation");
    println!("cargo:rustc-link-lib=dylib=swiftCore");
}
