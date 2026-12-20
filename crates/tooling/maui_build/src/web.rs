use super::{
    Build,
    build::{Project, capture, copy_tree, publish, run},
    tools::tool,
};
use anyhow::{Context, Result, ensure};
use std::{path::PathBuf, process::Command};

pub(super) fn web(b: &Build, p: &Project) -> Result<PathBuf> {
    let bindgen = tool("wasm-bindgen")?;
    let mut cmd = b.cargo("build");
    if b.threads {
        enable_threads(&mut cmd)?;
    }
    let wasm = b.artifact(p, Some(p.platform.target()), &mut cmd)?;
    let tmp = tempfile::tempdir_in(&p.out)?;
    if p.host().try_exists()? {
        copy_tree(&p.host(), tmp.path(), super::build::HostFiles::Web)?;
    }
    let mut index = p.host_file("index.html")?;
    if let Some(name) = &p.identity.display_name {
        let start = index
            .find("<title>")
            .context("missing <title> in web/index.html")?
            + "<title>".len();
        let end = index[start..]
            .find("</title>")
            .context("missing </title> in web/index.html")?;
        index.replace_range(start..start + end, &super::build::escape_markup(name));
    }
    std::fs::write(tmp.path().join("index.html"), index)?;
    if let Some(icon) = p.app_icon()? {
        icon.web(tmp.path())?;
    }
    run(Command::new(bindgen)
        .arg(wasm)
        .args(["--target", "web", "--out-name", "maui", "--out-dir"])
        .arg(tmp.path()))?;
    publish(tmp, &p.out.join("web"))
}

/// Only the Wasm target needs atomics. Build scripts and proc macros stay
/// on the host, and the user's toolchain and Cargo configuration stay intact.
fn enable_threads(cmd: &mut Command) -> Result<()> {
    let compiler = super::tools::configured("RUSTC").unwrap_or_else(|| "rustc".into());
    let version = String::from_utf8(capture(Command::new(&compiler).arg("--version"))?)?;
    ensure!(
        version.contains("nightly"),
        "maui build web --threads requires nightly Rust with rust-src"
    );
    let root = String::from_utf8(capture(
        Command::new(compiler).args(["--print", "sysroot"]),
    )?)?;
    if !std::path::Path::new(root.trim())
        .join("lib/rustlib/src/rust/library/std")
        .is_dir()
    {
        run(Command::new(tool("rustup")?).args(["component", "add", "rust-src"]))?;
    }
    let mut flags = std::env::var("CARGO_ENCODED_RUSTFLAGS").unwrap_or_else(|_| {
        std::env::var("RUSTFLAGS")
            .unwrap_or_default()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join("\x1f")
    });
    for flag in [
        "-Ctarget-feature=+atomics,+bulk-memory,+mutable-globals",
        "-Clink-arg=--shared-memory",
        "-Clink-arg=--max-memory=1073741824",
        "-Clink-arg=--import-memory",
        "-Clink-arg=--export=__wasm_init_tls",
        "-Clink-arg=--export=__tls_size",
        "-Clink-arg=--export=__tls_align",
        "-Clink-arg=--export=__tls_base",
    ] {
        if !flags.is_empty() {
            flags.push('\x1f')
        }
        flags.push_str(flag);
    }
    cmd.args([
        "--features",
        "maui_platform/multithreaded",
        "-Zbuild-std=std,panic_abort",
    ])
    .env("CARGO_ENCODED_RUSTFLAGS", flags);
    Ok(())
}
