use super::{
    Build,
    build::{Project, copy_tree, publish, run},
    tools::tool,
};
use anyhow::{Context, Result};
use std::{path::PathBuf, process::Command};

pub(super) fn web(b: &Build, p: &Project) -> Result<PathBuf> {
    let bindgen = tool("wasm-bindgen")?;
    let wasm = b.artifact(p, Some(p.platform.target()), &mut b.cargo("build"))?;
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
