use std::{env, path::PathBuf, process::Command};

fn output(command: &mut Command) -> String {
    let result = command.output().expect("run Xcode tool");
    assert!(
        result.status.success(),
        "{command:?} failed\n{}\n{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    String::from_utf8(result.stdout).expect("UTF-8 tool output").trim().into()
}

fn main() {
    let target = env::var("TARGET").unwrap();
    let (sdk, version, suffix, package) = match target.as_str() {
__TARGETS__
        _ => return,
    };
    println!("cargo:rerun-if-changed={package}/Package.swift");
    println!("cargo:rerun-if-changed={package}/Sources");
    println!("cargo:rerun-if-env-changed=DEVELOPER_DIR");
    let arch = if target.starts_with("aarch64") { "arm64" } else { "x86_64" };
    let triple = format!("{arch}-apple-{version}{suffix}");
    let sdk_path = output(Command::new("xcrun").args(["--sdk", sdk, "--show-sdk-path"]));
    let scratch = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("swift");
    let profile = if env::var("PROFILE").unwrap() == "release" { "release" } else { "debug" };
    let mut build = Command::new("xcrun");
    // Package.swift runs on the build host even when the library targets an Apple device or simulator.
    build.env_remove("SDKROOT").args(["--sdk", "macosx", "swift", "build", "--package-path", package, "--scratch-path"])
        .arg(&scratch).args(["--configuration", profile, "--triple", &triple, "--sdk", &sdk_path]);
    output(build.arg("--product").arg("__MODULE__"));
    let directory = output(build.arg("--show-bin-path"));
    // The resolved library directory is authoritative. SwiftPM also leaves a
    // convenience symlink under the scratch directory after a successful build.
    let alias = scratch.join(profile);
    if alias.is_symlink() {
        std::fs::remove_file(&alias).expect("remove the SwiftPM output alias");
    }
    let swiftc = PathBuf::from(output(Command::new("xcrun").args(["--find", "swiftc"])));
    let libs = swiftc.parent().unwrap().parent().unwrap().join("lib/swift").join(sdk);
    println!("cargo:rustc-link-search=native={directory}");
    println!("cargo:rustc-link-search=native={}", libs.display());
    println!("cargo:rustc-link-search=native={sdk_path}/usr/lib/swift");
    println!("cargo:rustc-link-lib=static=__MODULE__");
    println!("cargo:rustc-link-lib=framework=Foundation");
    println!("cargo:rustc-link-lib=dylib=swiftCore");
}
