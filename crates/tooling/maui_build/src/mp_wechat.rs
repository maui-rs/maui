//! Package the shared view and WebGL host without browser imports.
use super::{
    Build, Platform,
    build::{Project, capture, publish, run},
    tools::{configured, tool},
};
use anyhow::{Context, Result, ensure};
use maui_platform_mp_wechat::{RUNTIME, WASM_TARGET};
use std::{
    collections::BTreeSet,
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};
use wasm_encoder::{ExportKind, ExportSection, Module, RawSection};
use wasmparser::{ExternalKind, Parser, Payload};

fn build_wasm(b: &Build, p: &Project) -> Result<Vec<u8>> {
    let manifest = p.root.join("Cargo.toml");
    // The same manifest, features, lockfile and build.rs drive both plugin
    // selection and the page. Keep size optimizations local to this invocation.
    let mut cmd = b.cargo("rustc");
    cmd.args([
        "--lib",
        "--crate-type",
        "cdylib",
        "--target",
        WASM_TARGET,
        "--manifest-path",
    ])
    .arg(&manifest)
    .arg("--message-format=json-render-diagnostics")
    .env("MAUI_MIN_VERSION", &p.min);
    let profile = if b.release { "RELEASE" } else { "DEV" };
    let mut setting = |key: &str, value: &str| {
        let name = format!("CARGO_PROFILE_{profile}_{key}");
        if env::var_os(&name).is_none() {
            cmd.env(name, value);
        }
    };
    setting("OPT_LEVEL", if b.release { "z" } else { "s" });
    setting("PANIC", "abort");
    setting("STRIP", "true");
    if b.release {
        setting("LTO", "true");
        setting("CODEGEN_UNITS", "1");
    } else {
        setting("DEBUG_ASSERTIONS", "false");
        setting("DEBUG", "false");
    }
    let output = capture(&mut cmd).context("building the MAUI Wasm module for WeChat")?;
    for line in output.split(|&b| b == b'\n').filter(|l| !l.is_empty()) {
        let message: serde_json::Value = serde_json::from_slice(line)?;
        if message["reason"] != "compiler-artifact"
            || message["manifest_path"].as_str().map(Path::new) != Some(manifest.as_path())
        {
            continue;
        }
        if let Some(file) = message["filenames"].as_array().and_then(|files| {
            files
                .iter()
                .filter_map(|f| f.as_str())
                .find(|name| name.ends_with(".wasm"))
        }) {
            return prepare_wasm(&fs::read(file)?);
        }
    }
    anyhow::bail!("expected a cdylib Wasm artifact for {}", p.name)
}

// WXWebAssembly on iOS cannot export globals. Keep internal globals, dropping
// linker exports such as __heap_base. Only admit functions supplied by the page.
// https://developers.weixin.qq.com/miniprogram/dev/framework/performance/wasm.html
fn prepare_wasm(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut module = Module::new();
    let mut required = std::collections::BTreeSet::from([
        "memory",
        "_initialize",
        "maui_input",
        "maui_download",
        "maui_read_plugin",
        "maui_plugin_data",
        "maui_release_plugin",
        "maui_reply_plugin",
        "maui_output",
        "maui_event",
        "maui_instances",
        "maui_count",
        "maui_effects",
        "maui_effect_count",
        "maui_texture",
        "maui_frame",
        "maui_wake",
    ]);
    for payload in Parser::new(0).parse_all(bytes) {
        let payload = payload?;
        match payload {
            Payload::ImportSection(ref imports) => {
                for import in imports.clone().into_imports() {
                    let import = import?;
                    let supported = match import.module {
                        "maui" => matches!(
                            import.name,
                            "measure"
                                | "register_font"
                                | "register_cluster"
                                | "install_font"
                                | "measure_vertical"
                        ),
                        "wasi_snapshot_preview1" => matches!(
                            import.name,
                            "clock_time_get"
                                | "random_get"
                                | "environ_sizes_get"
                                | "environ_get"
                                | "fd_write"
                                | "fd_close"
                                | "fd_fdstat_get"
                                | "fd_filestat_get"
                                | "fd_prestat_get"
                                | "fd_prestat_dir_name"
                                | "fd_read"
                                | "fd_readdir"
                                | "fd_seek"
                                | "path_filestat_get"
                                | "path_open"
                                | "proc_exit"
                                | "sched_yield"
                        ),
                        _ => false,
                    };
                    ensure!(
                        supported && matches!(import.ty, wasmparser::TypeRef::Func(_)),
                        "unsupported WeChat import {}.{}",
                        import.module,
                        import.name
                    );
                }
                let (id, range) = payload
                    .as_section()
                    .context("missing Wasm import section")?;
                module.section(&RawSection {
                    id,
                    data: &bytes[range],
                });
            }
            Payload::MemorySection(ref memories) => {
                for memory in memories.clone() {
                    ensure!(
                        !memory?.shared,
                        "WXWebAssembly pages require unshared linear memory"
                    );
                }
                let (id, range) = payload
                    .as_section()
                    .context("missing Wasm memory section")?;
                module.section(&RawSection {
                    id,
                    data: &bytes[range],
                });
            }
            Payload::ExportSection(exports) => {
                let mut output = ExportSection::new();
                for entry in exports {
                    let entry = entry?;
                    let kind = match entry.kind {
                        ExternalKind::Func => ExportKind::Func,
                        ExternalKind::Memory => ExportKind::Memory,
                        ExternalKind::Table => ExportKind::Table,
                        ExternalKind::Global => continue,
                        _ => anyhow::bail!("unsupported Wasm export {}", entry.name),
                    };
                    if required.contains(entry.name) {
                        ensure!(
                            if entry.name == "memory" {
                                kind == ExportKind::Memory
                            } else {
                                kind == ExportKind::Func
                            },
                            "invalid Wasm export {}",
                            entry.name
                        );
                        required.remove(entry.name);
                    }
                    output.export(entry.name, kind, entry.index);
                }
                module.section(&output);
            }
            Payload::CustomSection(_) => {}
            _ => {
                if let Some((id, range)) = payload.as_section() {
                    module.section(&RawSection {
                        id,
                        data: &bytes[range],
                    });
                }
            }
        }
    }
    ensure!(
        required.is_empty(),
        "missing MAUI page exports {required:?}. Use maui_platform_mp_wechat::entry!"
    );
    Ok(module.finish())
}

// Only deploy Mini Program code and assets. Exclude CI scripts, keys, local
// settings and dependencies even when they are in the project directory.
fn mini_sources(root: &Path, src: &Path, dst: &Path) -> Result<()> {
    ensure!(!src.is_symlink(), "unexpected symlink");
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let name = entry.file_name();
        let text = name.to_str().context("non-UTF8 file name")?;
        if text.starts_with('.')
            || (root == src && text == "wasm")
            || matches!(
                text,
                "node_modules"
                    | "package.json"
                    | "package-lock.json"
                    | "project.private.config.json"
            )
        {
            continue;
        }
        let from = entry.path();
        let to = dst.join(name);
        if entry.file_type()?.is_dir() {
            mini_sources(root, &from, &to)?
        } else if entry.file_type()?.is_file()
            && matches!(
                from.extension().and_then(|s| s.to_str()),
                Some(
                    "js" | "json"
                        | "wxml"
                        | "wxs"
                        | "wxss"
                        | "png"
                        | "jpeg"
                        | "jpg"
                        | "svg"
                        | "gif"
                        | "webp"
                        | "wasm"
                        | "woff2"
                        | "ttf"
                        | "mp3"
                        | "mp4"
                        | "aac"
                        | "wav"
                        | "m4a"
                        | "woff"
                        | "otf"
                )
            )
        {
            fs::copy(from, to)?;
        }
    }
    Ok(())
}
fn valid_route(path: &str) -> Result<()> {
    maui_platform_mp_wechat::Route::parse(path.into())
        .map_err(|error| anyhow::anyhow!("{error}: {path:?}"))?;
    ensure!(
        !matches!(path.split('/').next(), Some("maui" | "plugins" | "wasm")),
        "reserved WeChat path {path}"
    );
    Ok(())
}

/// A route with no source files mounts the same Rust page in its own instance.
/// Partial host files remain user-owned and must form a complete custom page.
fn pages(dir: &Path) -> Result<()> {
    let app: serde_json::Value = serde_json::from_slice(&fs::read(dir.join("app.json"))?)?;
    let mut seen = BTreeSet::new();
    let mut add_pages = |package: &serde_json::Value, prefix: &str| -> Result<()> {
        let pages = package["pages"]
            .as_array()
            .context("missing WeChat pages")?;
        ensure!(!pages.is_empty(), "empty WeChat pages");
        for page in pages {
            let name = page.as_str().context("invalid page")?;
            valid_route(name)?;
            let route = format!("{prefix}{name}");
            ensure!(seen.insert(route.clone()), "duplicate WeChat page {route}");
            let file = dir.join(&route);
            let mut source = false;
            for ext in ["js", "wxml", "json", "wxss"] {
                source |= file.with_extension(ext).try_exists()?;
            }
            if source {
                for ext in ["js", "wxml"] {
                    ensure!(
                        file.with_extension(ext).is_file(),
                        "missing page {route}.{ext}"
                    );
                }
                continue;
            }
            ensure!(
                package["independent"] != true,
                "independent subpackage {prefix} needs its own page files"
            );
            fs::create_dir_all(file.parent().context("missing page directory")?)?;
            let depth = route.matches('/').count();
            let base = if depth == 0 {
                "./".into()
            } else {
                "../".repeat(depth)
            };
            for (ext, template) in [
                (
                    "js",
                    include_str!("../templates/mp-wechat/pages/index/index.js"),
                ),
                (
                    "wxml",
                    include_str!("../templates/mp-wechat/pages/index/index.wxml"),
                ),
                (
                    "wxss",
                    include_str!("../templates/mp-wechat/pages/index/index.wxss"),
                ),
                (
                    "json",
                    include_str!("../templates/mp-wechat/pages/index/index.json"),
                ),
            ] {
                fs::write(file.with_extension(ext), template.replace("../../", &base))?;
            }
        }
        Ok(())
    };
    add_pages(&app, "")?;
    ensure!(
        app.get("subpackages").is_none() || app.get("subPackages").is_none(),
        "use one WeChat subpackage declaration"
    );
    if let Some(packages) = app.get("subpackages").or_else(|| app.get("subPackages")) {
        let mut roots = BTreeSet::new();
        for package in packages.as_array().context("invalid WeChat subpackages")? {
            let root = package["root"]
                .as_str()
                .context("missing WeChat subpackage root")?
                .trim_end_matches('/');
            valid_route(root)?;
            ensure!(
                roots.insert(root),
                "duplicate WeChat subpackage root {root}"
            );
            add_pages(package, &format!("{root}/"))?;
        }
    }
    Ok(())
}

pub(super) fn build(b: &Build, p: &Project) -> Result<PathBuf> {
    fs::create_dir_all(&p.out)?;
    let temp = tempfile::tempdir_in(&p.out)?;
    let host = p.host();
    mini_sources(&host, &host, temp.path())?;
    let runtime = temp.path().join("maui");
    fs::create_dir(&runtime).context("maui/ is reserved for the MAUI runtime")?;
    let module = if b.release { "app.wasm.br" } else { "app.wasm" };
    for (name, source) in RUNTIME {
        fs::write(
            runtime.join(name),
            source
                .replace("__MAUI_MINIMUM__", &p.min)
                .replace("__MAUI_WASM__", module),
        )?;
    }
    let config = temp.path().join("project.config.json");
    let mut data: serde_json::Value = serde_json::from_slice(&fs::read(&config)?)?;
    ensure!(
        data.is_object() && (data["setting"].is_null() || data["setting"].is_object()),
        "invalid WeChat project.config.json or setting"
    );
    if let Ok(id) = env::var("MAUI_MP_WECHAT_APPID") {
        data["appid"] = id.into();
    }
    if let Some(name) = &p.identity.display_name {
        data["projectname"] = name.as_str().into();
        let app_path = temp.path().join("app.json");
        let mut app: serde_json::Value = serde_json::from_slice(&fs::read(&app_path)?)?;
        ensure!(
            app.is_object() && (app["window"].is_object() || app["window"].is_null()),
            "invalid app.json window"
        );
        app["window"]["navigationBarTitleText"] = name.as_str().into();
        fs::write(app_path, serde_json::to_vec_pretty(&app)?)?;
    }
    data["setting"]["minified"] = b.release.into();
    data["libVersion"] = p.min.clone().into();
    fs::write(config, serde_json::to_vec_pretty(&data)?)?;
    let input = tempfile::tempdir_in(&p.out)?;
    let ts = input.path().join("plugins");
    p.plugins(b, &ts)?;
    let dest = temp.path().join("plugins");
    fs::create_dir(&dest).context("plugins/ is reserved for generated plugin adapters")?;
    if fs::metadata(ts.join("index.ts"))?.len() == 0 {
        fs::write(dest.join("index.js"), "module.exports = {}\n")?;
    } else {
        let tsc = tool("tsc")
            .context("install the WeChat compiler with npm install --prefix platforms/mp-wechat")?;
        // Ambient host declarations keep builds independent of browser typings.
        let globals = input.path().join("mp-wechat.d.ts");
        fs::write(&globals, "declare const wx: any;\n")?;
        run(Command::new(tsc)
            .args(["--noEmitOnError", "--skipLibCheck", "--rootDir"])
            .arg(&ts)
            .args(["--target", "es2018", "--module", "commonjs", "--outDir"])
            .arg(dest)
            .arg(ts.join("index.ts"))
            .arg(globals))?;
    }
    ensure!(
        temp.path().join("app.js").is_file(),
        "missing platforms/mp-wechat/app.js"
    );
    pages(temp.path())?;
    let bytes = build_wasm(b, p)?;
    // WXWebAssembly decodes .wasm.br natively. Only ship one copy.
    // https://developers.weixin.qq.com/miniprogram/dev/framework/performance/wasm.html
    if b.release {
        let raw = input.path().join("app.wasm");
        fs::write(&raw, &bytes)?;
        let compressed = capture(Command::new(tool("node")?)
            .args(["-e", "process.stdout.write(require('node:zlib').brotliCompressSync(require('node:fs').readFileSync(process.argv[1])))"])
            .arg(&raw)).context("compressing WeChat Wasm")?;
        ensure!(!compressed.is_empty(), "missing compressed Wasm module");
        fs::write(runtime.join(module), &compressed)?;
        println!(
            "MAUI Wasm module: {} bytes ({} before Brotli)",
            compressed.len(),
            bytes.len()
        );
    } else {
        fs::write(runtime.join(module), &bytes)?;
        println!("MAUI Wasm module: {} bytes", bytes.len());
    }
    publish(temp, &p.out.join("mp-wechat"))
}

/// Network operations are only reachable through explicit preview/upload commands.
pub fn mp_wechat_ci(
    platform: Platform,
    version: Option<String>,
    features: Vec<String>,
) -> Result<()> {
    ensure!(
        platform == Platform::MpWechat,
        "preview and upload require mp-wechat"
    );
    if let Some(s) = &version {
        ensure!(!s.trim().is_empty(), "missing version");
    }
    let key = configured("MAUI_MP_WECHAT_PRIVATE_KEY")
        .context("set MAUI_MP_WECHAT_PRIVATE_KEY to a code upload key path")?
        .canonicalize()?;
    let project = Project::open(platform, None, false)?;
    ensure!(
        key.is_file() && !key.starts_with(project.host()) && !key.starts_with(&project.out),
        "keep the upload key outside the host and build directory"
    );
    project.check_host()?;
    super::tools::ensure_rust_target(WASM_TARGET)?;
    let path = build(
        &Build {
            release: true,
            features,
            ..Default::default()
        },
        &project,
    )?;
    let data: serde_json::Value =
        serde_json::from_slice(&fs::read(path.join("project.config.json"))?)?;
    ensure!(
        data["appid"]
            .as_str()
            .is_some_and(|s| s.starts_with("wx") && s.len() > 2),
        "configure MAUI_MP_WECHAT_APPID"
    );
    let mut cmd = Command::new(tool("node")?);
    cmd.env("MAUI_MP_WECHAT_PRIVATE_KEY", key)
        .arg(project.host().join("ci.cjs"))
        .arg(path)
        .arg(project.out.join("preview.png"));
    if let Some(v) = version {
        cmd.arg(v);
    }
    run(&mut cmd)
}

#[cfg(test)]
mod tests {
    use super::*;
    use wasm_encoder::{MemorySection, MemoryType};

    #[test]
    fn rejects_shared_memory_before_packaging_a_page() {
        let mut module = Module::new();
        let mut memory = MemorySection::new();
        memory.memory(MemoryType {
            minimum: 1,
            maximum: Some(2),
            memory64: false,
            shared: true,
            page_size_log2: None,
        });
        module.section(&memory);
        let result = prepare_wasm(&module.finish()).unwrap_err();
        assert!(result.to_string().contains("unshared linear memory"));
    }
}
