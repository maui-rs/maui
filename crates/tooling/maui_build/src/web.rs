use super::{
    Build,
    build::{Project, capture, check_output, copy_tree, publish, run},
    tools::tool,
};
use anyhow::{Context, Result, ensure};
use std::{path::PathBuf, process::Command};

pub(super) fn web(b: &Build, p: &Project) -> Result<PathBuf> {
    let out = match &b.output_dir {
        None => p.out.join("web"),
        Some(dir) => {
            let path = p.root.join(dir);
            ensure!(
                !dir.as_os_str().is_empty() && !path.starts_with(p.host()),
                "web output must be separate from platforms/web"
            );
            let parent = path.parent().context("expected a web output directory")?;
            std::fs::create_dir_all(parent)?;
            let parent = parent.canonicalize()?;
            let dest = parent.join(
                path.file_name()
                    .context("expected a web output directory")?,
            );
            ensure!(
                !dest.starts_with(p.host()) && !dest.is_symlink(),
                "web output must be separate from platforms/web"
            );
            check_output(&dest)?;
            dest
        }
    };
    let index = render_index(
        p.host_file("index.html")?,
        b.base_href.as_ref(),
        p.identity.display_name.as_deref(),
    )?;
    let mut cmd = b.cargo("build");
    if b.release {
        // rustc's strip=symbols also removes target_features. wasm-bindgen
        // needs that section, so let it strip the final module instead.
        cmd.env("CARGO_PROFILE_RELEASE_STRIP", "none");
    }
    if b.threads {
        enable_threads(&mut cmd)?;
    }
    let (wasm, version) = b.compile(p, Some(p.platform.target()), &mut cmd)?;
    let bindgen = bindgen(version.as_deref(), b.offline)?;
    let tmp = tempfile::tempdir_in(out.parent().context("web output directory")?)?;
    if p.host().try_exists()? {
        copy_tree(&p.host(), tmp.path(), super::build::HostFiles::Web)?;
    }
    std::fs::write(tmp.path().join("index.html"), index)?;
    if let Some(icon) = p.app_icon()? {
        icon.web(tmp.path())?;
    }
    let mut cmd = Command::new(bindgen);
    cmd.arg(wasm)
        .args(["--target", "web", "--out-name", "maui", "--out-dir"])
        .arg(tmp.path());
    if b.release {
        cmd.arg("--remove-name-section");
    }
    run(&mut cmd)?;
    publish(tmp, &out)
}

/// Keep each CLI version isolated. Installing one project's Web tooling must
/// never replace the executable another project uses.
fn bindgen(required: Option<&str>, offline: bool) -> Result<PathBuf> {
    use super::tools::{binary, configured, home};
    if let Some(explicit) = configured("MAUI_WASM_BINDGEN") {
        return binary(explicit)
            .context("MAUI_WASM_BINDGEN must point to the wasm-bindgen executable");
    }
    let Some(version) = required else {
        return tool("wasm-bindgen");
    };
    ensure!(
        version.split('.').count() == 3
            && version
                .split('.')
                .all(|n| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit())),
        "cannot install wasm-bindgen {version}, set MAUI_WASM_BINDGEN explicitly"
    );
    let root = configured("CARGO_HOME")
        .unwrap_or_else(|| home().join(".cargo"))
        .join("maui/wasm-bindgen")
        .join(version);
    let exe = root.join("bin/wasm-bindgen");
    if let Some(cached) = binary(exe.clone()) {
        return Ok(cached);
    }
    if let Ok(path) = tool("wasm-bindgen")
        && let Ok(output) = capture(Command::new(&path).arg("--version"))
        && String::from_utf8_lossy(&output).split_whitespace().nth(1) == Some(version)
    {
        return Ok(path);
    }
    eprintln!("Installing wasm-bindgen-cli {version} for MAUI");
    let mut cmd = Command::new("cargo");
    cmd.args(["install", "--quiet", "--locked", "--root"])
        .arg(&root)
        .args([
            "--bin",
            "wasm-bindgen",
            "--version",
            &format!("={version}"),
            "wasm-bindgen-cli",
        ]);
    if offline {
        cmd.arg("--offline");
    }
    run(&mut cmd).with_context(|| {
        format!(
            "install wasm-bindgen-cli {version} or set MAUI_WASM_BINDGEN to a matching executable"
        )
    })?;
    binary(exe).context("cargo install did not produce wasm-bindgen")
}

/// A site-relative directory, shared by the generated HTML and the local preview.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BaseHref(String);

impl std::str::FromStr for BaseHref {
    type Err = anyhow::Error;

    fn from_str(path: &str) -> Result<Self> {
        ensure!(
            path.starts_with('/') && path.ends_with('/'),
            "--base-href must start and end with '/', e.g. /examples/material_ui/"
        );
        ensure!(
            !path.contains("//")
                && path.split('/').all(|part| {
                    !matches!(part, "." | "..")
                        && part
                            .chars()
                            .all(|c| c.is_alphanumeric() || "-._~".contains(c))
                }),
            "--base-href must be a local URL path with no empty or relative segments, e.g. /examples/material_ui/"
        );
        Ok(Self(path.to_owned()))
    }
}

impl BaseHref {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

// Edit just the head of the staged copy. A tokenizer keeps comments, scripts
// and quoted attribute values containing HTML out of the matching logic.
fn render_index(mut html: String, base: Option<&BaseHref>, title: Option<&str>) -> Result<String> {
    use super::build::escape_markup;
    use html5gum::{DefaultEmitter, Token, Tokenizer};

    if base.is_none() && title.is_none() {
        return Ok(html);
    }
    let mut emitter = DefaultEmitter::<usize>::new_with_span();
    emitter.naively_switch_states(true);
    let mut head = None;
    let mut old_base = None;
    let mut title_start = None;
    let mut title_range = None;
    let mut templates = 0u32;
    for token in Tokenizer::new_with_emitter(html.as_str(), emitter) {
        match token? {
            Token::StartTag(tag) if tag.name == b"template" => templates += 1,
            Token::EndTag(tag) if tag.name == b"template" => {
                templates = templates.saturating_sub(1)
            }
            _ if templates > 0 => continue,
            Token::StartTag(tag) if tag.name == b"body" => break,
            Token::EndTag(tag) if tag.name == b"head" => break,
            Token::StartTag(tag) if tag.name == b"head" => head = Some(tag.span.end),
            Token::StartTag(tag) if tag.name == b"base" && base.is_some() => {
                ensure!(
                    old_base.is_none(),
                    "multiple <base> elements in platforms/web/index.html"
                );
                old_base = Some(tag);
            }
            Token::StartTag(tag) if tag.name == b"title" && title_range.is_none() => {
                title_start = Some(tag.span.end);
            }
            Token::EndTag(tag) if tag.name == b"title" && title_start.is_some() => {
                title_range = title_start.take().map(|start| start..tag.span.start);
            }
            _ => {}
        }
    }
    let mut insert = String::new();
    let mut edits = Vec::new();
    if let Some(base) = base {
        insert.push_str(&format!(r#"<base href="{}""#, base.as_str()));
        if let Some(tag) = old_base {
            // Keep the base target and other attributes. Move the tag ahead of
            // links and scripts so even the first relative URL uses this base.
            for (name, value) in tag.attributes {
                if name != b"href" {
                    insert.push_str(&format!(
                        r#" {}="{}""#,
                        std::str::from_utf8(&name)?,
                        escape_markup(std::str::from_utf8(&value)?)
                    ));
                }
            }
            edits.push((tag.span.start..tag.span.end, String::new()));
        }
        insert.push('>');
    }
    if let Some(title) = title {
        ensure!(
            title_start.is_none(),
            "unclosed <title> in platforms/web/index.html"
        );
        let title = escape_markup(title);
        if let Some(range) = title_range {
            edits.push((range, title));
        } else {
            insert.push_str(&format!("<title>{title}</title>"));
        }
    }
    if !insert.is_empty() {
        let head = head.context("missing <head> in platforms/web/index.html")?;
        edits.push((head..head, insert));
    }
    edits.sort_by_key(|(range, _)| range.end);
    for (range, text) in edits.into_iter().rev() {
        html.replace_range(range, &text);
    }
    Ok(html)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base_must_be_a_site_directory() {
        for href in ["/", "/examples/material_ui/", "/apps/v2.0-rc1/", "/预览/"] {
            assert_eq!(href.parse::<BaseHref>().unwrap().as_str(), href);
        }
        for href in [
            "",
            "app/",
            "/app",
            "./",
            "//host/",
            "/app//sub/",
            "/./",
            "/a/../",
            "/a?b/",
            "/#/",
            "/%2e%2e/",
            "/a b/",
            "/a\\b/",
            "/x\"/>/",
            "https://host/",
        ] {
            assert!(href.parse::<BaseHref>().is_err(), "{href}");
        }
    }

    #[test]
    fn base_precedes_relative_assets_and_only_replaces_the_real_element() -> Result<()> {
        let html = r#"<!doctype html><!-- <head> --><HEAD data-v="a>b">
<script>const ex = '<base href="ignored">';</script>
<template><base href="/template/"></template>
<link href="./app.css"><Base target='_blank' href=/old/ data-id='a&amp;b'>
<TITLE lang='en'>App</TITLE></HEAD><body>Title</body>"#;
        assert_eq!(render_index(html.into(), None, None)?, html);
        let base = "/examples/material_ui/".parse()?;
        let page = render_index(html.into(), Some(&base), Some("New & <UI>"))?;
        assert!(page.contains(r#"<HEAD data-v="a>b"><base href="/examples/material_ui/" data-id="a&amp;b" target="_blank">"#), "{page}");
        assert!(page.contains(r#"<script>const ex = '<base href="ignored">';</script>"#));
        assert!(page.contains("<TITLE lang='en'>New &amp; &lt;UI&gt;</TITLE>"));
        assert!(page.contains(r#"<template><base href="/template/"></template>"#));
        assert!(!page.contains("/old/"));
        Ok(())
    }

    #[test]
    fn custom_base_is_preserved_without_a_flag() -> Result<()> {
        let html = "<html><head><base href='/custom/'></head></html>";
        let page = render_index(html.into(), None, Some("Title"))?;
        assert!(page.contains("<base href='/custom/'>"));
        assert!(page.contains("<title>Title</title>"));
        let base = "/".parse()?;
        for invalid in ["<body>", "<head><base><base></head>"] {
            assert!(render_index(invalid.into(), Some(&base), None).is_err());
        }
        Ok(())
    }
}
