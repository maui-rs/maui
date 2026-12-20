use std::{env, path::PathBuf};

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("freebsd")
        || !cfg!(any(feature = "x11", feature = "wayland"))
    {
        return;
    }

    // FreeBSD installs xkbcommon and libxcb under LOCALBASE. Cross builds
    // should use the target sysroot unless a prefix is explicitly supplied.
    println!("cargo::rerun-if-env-changed=LOCALBASE");
    let prefix = match env::var_os("LOCALBASE") {
        Some(path) => PathBuf::from(path),
        None if env::var_os("HOST") == env::var_os("TARGET") => PathBuf::from("/usr/local"),
        None => return,
    };
    println!(
        "cargo::rustc-link-search=native={}",
        prefix.join("lib").display()
    );
}
