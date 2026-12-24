//! The CLI and native toolchains share one Cargo resolution and build profile.
use super::{Platform, host, inspect_target};
use anyhow::{Context, Result, bail, ensure};
use clap::ValueEnum;
use std::{
    collections::BTreeSet,
    env,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
pub enum Format {
    Apk,
    Aab,
    Hap,
    App,
    Ipa,
    Dmg,
    Exe,
    Msix,
    Bin,
    Deb,
    Rpm,
    Pkg,
    Web,
    MpWechat,
}

#[derive(Debug, Default, Clone, clap::Args)]
#[group(id = "BuildOptions")]
pub struct Build {
    /// Package an independent HarmonyOS smart watch application.
    #[arg(long)]
    pub wearable: bool,
    /// Build a shared-memory WebAssembly app using the active nightly toolchain.
    #[arg(long)]
    pub threads: bool,
    /// Serve web assets from an absolute path such as /examples/material_ui/.
    #[arg(long, value_name = "PATH")]
    pub base_href: Option<super::BaseHref>,
    /// Write the web build to this directory instead of build/web.
    #[arg(long, short = 'o', value_name = "DIR")]
    pub output_dir: Option<PathBuf>,
    /// Require an up-to-date Cargo.lock.
    #[arg(long)]
    pub locked: bool,
    /// Use only locally cached Cargo dependencies.
    #[arg(long)]
    pub offline: bool,
    /// Suppress Cargo progress and the output path.
    #[arg(short = 'q', long)]
    pub quiet: bool,
    /// Native output format. Defaults to an installable development build.
    #[arg(long, value_enum)]
    pub format: Option<Format>,
    /// Build an optimized release.
    #[arg(short = 'r', long)]
    pub release: bool,
    /// Include optional dependencies activated by these Cargo features.
    #[arg(short = 'F', long, value_delimiter = ',')]
    pub features: Vec<String>,
}

pub(super) fn run(cmd: &mut Command) -> Result<()> {
    let tool = cmd.get_program().to_string_lossy().into_owned();
    #[expect(
        clippy::disallowed_methods,
        reason = "CLI must wait for native build steps"
    )]
    let status = cmd
        .status()
        .with_context(|| format!("could not start {tool}"))?;
    ensure!(status.success(), "{tool} failed ({status})");
    Ok(())
}

pub(super) fn capture(cmd: &mut Command) -> Result<Vec<u8>> {
    let tool = cmd.get_program().to_string_lossy().into_owned();
    #[expect(clippy::disallowed_methods, reason = "read native tool output")]
    let out = cmd
        .stderr(Stdio::inherit())
        .output()
        .with_context(|| format!("could not start {tool}"))?;
    ensure!(out.status.success(), "{tool} failed ({})", out.status);
    Ok(out.stdout)
}

/// Only the HarmonyOS build workspace is compiler input. For published
/// resources use a positive list, including in nested asset directories.
#[derive(Clone, Copy)]
pub(super) enum HostFiles {
    Web,
    Msix,
    HarmonyProject,
}

impl HostFiles {
    fn accepts(self, path: &Path) -> bool {
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        match self {
            Self::HarmonyProject => true,
            Self::Msix => matches!(
                ext.as_str(),
                "png" | "jpg" | "jpeg" | "ico" | "pri" | "dll" | "winmd"
            ),
            Self::Web => matches!(
                ext.as_str(),
                "html"
                    | "htm"
                    | "js"
                    | "mjs"
                    | "wasm"
                    | "css"
                    | "json"
                    | "webmanifest"
                    | "xml"
                    | "txt"
                    | "svg"
                    | "png"
                    | "jpeg"
                    | "jpg"
                    | "gif"
                    | "avif"
                    | "webp"
                    | "ico"
                    | "woff"
                    | "woff2"
                    | "ttf"
                    | "otf"
                    | "ogg"
                    | "mp3"
                    | "wav"
                    | "m4a"
                    | "mp4"
                    | "webm"
                    | "vtt"
                    | "pdf"
                    | "bin"
                    | "data"
            ),
        }
    }
}

pub(super) fn copy_tree(src: &Path, dst: &Path, files: HostFiles) -> Result<()> {
    ensure!(
        src.is_dir() && !src.is_symlink(),
        "missing source directory {}",
        src.display()
    );
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(text) = name.to_str() else {
            bail!("non-UTF8 source name")
        };
        if text.starts_with('.')
            || (matches!(files, HostFiles::Web | HostFiles::Msix)
                && matches!(
                    text,
                    "target"
                        | "package.json"
                        | "package-lock.json"
                        | "tsconfig.json"
                        | "deno.json"
                        | "npm-shrinkwrap.json"
                ))
            || matches!(
                text,
                "node_modules"
                    | "oh_modules"
                    | "build"
                    | "local.properties"
                    | "project.private.config.json"
            )
        {
            continue;
        }
        let file_type = entry.file_type()?;
        ensure!(
            !file_type.is_symlink(),
            "symlink in host project: {}",
            entry.path().display()
        );
        let to = dst.join(&name);
        if file_type.is_dir() {
            copy_tree(&entry.path(), &to, files)?;
        } else if file_type.is_file() && files.accepts(&entry.path()) {
            fs::copy(entry.path(), to)?;
        }
    }
    Ok(())
}

pub(super) fn check_output(path: &Path) -> Result<()> {
    ensure!(
        !path.is_symlink()
            && (!path.try_exists()?
                || (path.is_dir()
                    && (path.join(".maui-generated").is_file()
                        || fs::read_dir(path)?.next().is_none()))),
        "unmanaged output directory {}",
        path.display()
    );
    Ok(())
}

// Only replace empty directories and prior MAUI builds. Keep the last good
// output until the new one is ready, including on a failed rename.
pub(super) fn publish(dir: tempfile::TempDir, path: &Path) -> Result<PathBuf> {
    let parent = path.parent().context("output directory")?;
    let backup = tempfile::tempdir_in(parent)?;
    let prev = backup.path().join("previous");
    fs::write(dir.path().join(".maui-generated"), "")?;
    check_output(path)?;
    if path.exists() {
        fs::rename(path, &prev)?;
    }
    if let Err(error) = fs::rename(dir.path(), path) {
        if prev.exists() {
            fs::rename(prev, path)?
        }
        return Err(error.into());
    }
    Ok(path.to_owned())
}

pub(super) fn escape_markup(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

pub(super) fn host_path(root: &Path, platform: Platform) -> PathBuf {
    root.join("platforms").join(platform.name())
}

pub(super) struct Project {
    pub name: String,
    pub version: String,
    pub root: PathBuf,
    pub out: PathBuf,
    pub platform: Platform,
    pub min: String,
    pub format: Format,
    pub icon: Option<PathBuf>,
    pub identity: super::settings::Identity,
}

/// Validate the application entry point and return its optional platform list.
/// A library can declare the same platforms without becoming an application.
#[doc(hidden)]
pub fn application_platforms(
    root: &Path,
    manifest: &toml::Table,
) -> Result<Option<BTreeSet<Platform>>> {
    let package = manifest
        .get("package")
        .context("expected a Cargo package")?;
    let maui = package
        .get("metadata")
        .and_then(|metadata| metadata.get("maui"));
    let explicit_bin = manifest
        .get("bin")
        .and_then(toml::Value::as_array)
        .is_some_and(|bins| !bins.is_empty());
    let implicit_bin = package.get("autobins").and_then(toml::Value::as_bool) != Some(false)
        && root.join("src/main.rs").is_file();
    ensure!(
        maui.and_then(|m| m.get("plugin")).is_none() && (explicit_bin || implicit_bin),
        "expected a MAUI application, run this command in the example app instead"
    );
    maui.and_then(|m| m.get("platforms"))
        .map(|names| {
            let names = names.as_array().context("platforms must be a list")?;
            Platform::parse_list(names.iter().map(toml::Value::as_str))
        })
        .transpose()
}

impl Project {
    pub(super) fn open(platform: Platform, fmt: Option<Format>, wearable: bool) -> Result<Self> {
        use Format::*;
        let supported: &[Format] = match platform {
            Platform::Android => &[Apk, Aab],
            Platform::Ohos => &[Hap, App],
            Platform::Ios | Platform::Tvos | Platform::Watchos => &[App, Ipa],
            Platform::Macos => &[App, Dmg],
            Platform::Windows => &[Exe, Msix],
            Platform::Linux => &[Bin, Deb, Rpm],
            Platform::Freebsd => &[Bin, Pkg],
            Platform::Web => &[Web],
            Platform::MpWechat => &[MpWechat],
        };
        let format = fmt.unwrap_or(supported[0]);
        ensure!(
            supported.contains(&format),
            "unsupported format for {}. Expected {supported:?}",
            platform.name()
        );
        let root = env::current_dir()?;
        let manifest = fs::read_to_string(root.join("Cargo.toml"))
            .context("run in an application directory")?
            .parse::<toml::Table>()?;
        let package = manifest
            .get("package")
            .context("expected a Cargo package")?;
        let version = package
            .get("version")
            .and_then(|n| n.as_str())
            .unwrap_or(super::DEFAULT_PROJECT_VERSION)
            .to_owned();
        let name = package
            .get("name")
            .and_then(|n| n.as_str())
            .context("missing package name")?
            .to_owned();
        ensure!(
            !name.is_empty()
                && name
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c)),
            "invalid application name"
        );
        if let Some(selected) = application_platforms(&root, &manifest)? {
            ensure!(
                selected.contains(&platform),
                "{} was not selected when creating this app",
                platform.name()
            );
        }
        let key = platform.minimum_env();
        let min =
            env::var(key).unwrap_or_else(|_| platform.minimum_for(wearable).unwrap_or("0").into());
        platform.validate_for(&min, wearable)?;
        if matches!(platform, Platform::Android | Platform::Ohos) {
            min.parse::<u32>().context("expected a numeric API level")?;
        }
        let settings = super::settings::Settings::parse(&manifest, platform, &root)?;
        let out = root.join("build");
        ensure!(!out.is_symlink(), "build directory must be local");

        Ok(Self {
            name,
            version,
            icon: settings.icon,
            identity: settings.identity,
            root,
            out,
            platform,
            min,
            format,
        })
    }

    pub(super) fn check_host(&self) -> Result<()> {
        let required: &[&str] = match self.platform {
            Platform::Android => &["app/src/main/AndroidManifest.xml"],
            Platform::Ohos => &[
                "AppScope/app.json5",
                "entry/src/main/module.json5",
                "build-profile.json5",
            ],
            Platform::MpWechat => &["app.json", "project.config.json", "app.js", "wasm/lib.rs"],
            Platform::Ios
            | Platform::Tvos
            | Platform::Watchos
            | Platform::Macos
            | Platform::Windows
            | Platform::Linux
            | Platform::Freebsd
            | Platform::Web => &[],
        };
        let host = self.host();
        if self.platform == Platform::MpWechat {
            let wasm = host.join("wasm");
            ensure!(
                !wasm.is_symlink() && !wasm.join("lib.rs").is_symlink(),
                "expected a local WeChat page entry"
            );
            ensure!(
                !wasm.join("Cargo.toml").try_exists()?,
                "declare WeChat dependencies in the app Cargo.toml. A nested wasm/Cargo.toml is unsupported"
            );
        }
        for file in required {
            let path = host.join(file);
            ensure!(
                path.is_file(),
                "missing {}. Run `maui platform init {}` to restore missing files",
                path.display(),
                self.platform.name()
            );
        }
        Ok(())
    }

    pub(super) fn rust_target(&self) -> Option<&'static str> {
        match self.platform {
            p if self.format == Format::Ipa && p.apple_device_target().is_some() => {
                p.apple_device_target()
            }
            Platform::Ios
            | Platform::Tvos
            | Platform::Watchos
            | Platform::Android
            | Platform::Ohos
            | Platform::Web
            | Platform::MpWechat => Some(self.platform.target()),
            Platform::Macos | Platform::Windows | Platform::Linux | Platform::Freebsd => None,
        }
    }

    pub(super) fn app_icon(&self) -> Result<Option<super::icons::Icon>> {
        self.icon
            .as_deref()
            .map(super::icons::Icon::load)
            .transpose()
    }
    pub(super) fn host(&self) -> PathBuf {
        host_path(&self.root, self.platform)
    }
    // Missing single-file manifests can use exactly the default that new would write.
    // Propagate invalid or unreadable user files instead of masking errors.
    pub(super) fn host_file(&self, file: &str) -> Result<String> {
        let path = self.host().join(file);
        ensure!(!path.is_symlink(), "unexpected symlink {}", path.display());
        match fs::read_to_string(&path) {
            Ok(data) => Ok(data),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => super::scaffold::default_file(
                self.platform,
                &self.name,
                &self.version,
                &self.identity.org,
                file,
            ),
            Err(e) => Err(e).with_context(|| format!("cannot read {}", path.display())),
        }
    }

    pub(super) fn plugins(&self, b: &Build, dir: &Path) -> Result<()> {
        let plugins = inspect_target(self.platform, super::Mode::Package(b), b.wearable)?;
        super::permissions::check(
            &plugins,
            self.platform,
            Some(&self.min),
            &self.host(),
            false,
        )?;
        host::write(&plugins, self.platform, Some(&self.min), dir, true)
    }
}

/// A built application and the settings used to package it.
pub struct Artifact {
    project: Project,
    pub path: PathBuf,
}

impl Artifact {
    /// Run a desktop app directly when the CLI needs to own the process.
    /// In particular, `open` exits before the macOS app itself does.
    pub fn desktop_executable(&self) -> Result<PathBuf> {
        let p = &self.project;
        let path = match (p.platform, p.format) {
            (Platform::Macos, Format::App) => self.path.join("Contents/MacOS").join(&p.name),
            (Platform::Linux | Platform::Freebsd, Format::Bin)
            | (Platform::Windows, Format::Exe) => self.path.clone(),
            _ => anyhow::bail!("expected a runnable desktop artifact"),
        };
        ensure!(
            path.is_file(),
            "missing application binary {}",
            path.display()
        );
        Ok(path)
    }

    pub fn launch(&self, device: Option<&str>, args: &[OsString]) -> Result<()> {
        super::tools::launch(&self.project, &self.path, device, args)
    }
}

impl Build {
    pub fn cargo(&self, verb: &str) -> Command {
        self.cargo_with_manifest(verb, None)
    }

    /// Build a Cargo invocation for a local project or an explicit manifest.
    pub fn cargo_with_manifest(&self, verb: &str, manifest: Option<&Path>) -> Command {
        let mut cmd = Command::new("cargo");
        cmd.arg(verb);
        if let Some(path) = manifest {
            cmd.arg("--manifest-path").arg(path);
        }
        if self.release {
            cmd.arg("--release");
        }
        if self.quiet {
            cmd.arg("--quiet");
        }
        self.configure_cargo(&mut cmd);
        cmd
    }

    pub(super) fn configure_cargo(&self, cmd: &mut Command) {
        if self.locked {
            cmd.arg("--locked");
        }
        if self.offline {
            cmd.arg("--offline");
        }
        if !self.features.is_empty() {
            cmd.arg("--features").arg(self.features.join(","));
        }
    }

    pub(super) fn artifact(
        &self,
        project: &Project,
        target: Option<&str>,
        cmd: &mut Command,
    ) -> Result<PathBuf> {
        self.compile(project, target, cmd).map(|(path, _)| path)
    }

    // Use the version from the actual build graph. A workspace lockfile can
    // contain other wasm-bindgen versions from unrelated targets.
    pub(super) fn compile(
        &self,
        project: &Project,
        target: Option<&str>,
        cmd: &mut Command,
    ) -> Result<(PathBuf, Option<String>)> {
        let library = matches!(project.platform, Platform::Android | Platform::Ohos);
        if library {
            cmd.args(["--lib", "--crate-type", "cdylib"]);
        } else {
            cmd.args(["--bin", &project.name]);
        }
        if let Some(t) = target {
            cmd.arg("--target").arg(t);
        }
        let data = capture(cmd.arg("--message-format=json-render-diagnostics"))?;
        let mut output = None;
        let mut bindgen = None;
        for line in data.split(|&b| b == b'\n').filter(|l| !l.is_empty()) {
            let value: serde_json::Value = serde_json::from_slice(line)?;
            if value["reason"] != "compiler-artifact" {
                continue;
            }
            if project.platform == Platform::Web
                && value["target"]["name"] == "wasm_bindgen"
                && let Some((_, version)) = value["package_id"]
                    .as_str()
                    .and_then(|id| id.rsplit_once("#wasm-bindgen@"))
            {
                ensure!(
                    bindgen.as_deref().is_none_or(|v| v == version),
                    "multiple wasm-bindgen versions in this Web build"
                );
                bindgen = Some(version.to_owned());
            }
            if value["manifest_path"].as_str().map(Path::new)
                != Some(project.root.join("Cargo.toml").as_path())
            {
                continue;
            }
            let path = if library {
                value["filenames"].as_array().and_then(|f| {
                    f.iter()
                        .filter_map(|v| v.as_str())
                        .find(|s| s.ends_with(".so"))
                })
            } else {
                value["executable"].as_str()
            };
            if let Some(path) = path {
                output = Some(PathBuf::from(path))
            }
        }
        output
            .filter(|p| p.is_file())
            .context("Cargo did not produce the application artifact")
            .map(|path| (path, bindgen))
    }

    pub fn validate(&self, platform: Option<Platform>) -> Result<()> {
        ensure!(
            !self.threads || platform == Some(Platform::Web),
            "--threads requires web"
        );
        ensure!(
            self.base_href.is_none() || platform == Some(Platform::Web),
            "--base-href requires web"
        );
        ensure!(
            self.output_dir.is_none() || platform == Some(Platform::Web),
            "--output-dir requires web"
        );
        ensure!(
            !self.wearable || platform == Some(Platform::Ohos),
            "--wearable requires ohos"
        );
        ensure!(
            self.format.is_none() || platform.is_some(),
            "specify a platform with --format"
        );
        Ok(())
    }

    pub fn package(&self, platform: Platform, for_run: bool) -> Result<Artifact> {
        self.validate(Some(platform))?;
        let p = Project::open(platform, self.format, self.wearable)?;
        p.check_host()?;
        if for_run {
            ensure!(
                !matches!(
                    p.format,
                    Format::Aab
                        | Format::Dmg
                        | Format::Msix
                        | Format::Deb
                        | Format::Rpm
                        | Format::Pkg
                ) && !(platform == Platform::Ohos && p.format == Format::App),
                "use the default format for run"
            );
        }
        fs::create_dir_all(&p.out)?;
        if platform.apple_device_target().is_some() {
            ensure!(
                cfg!(target_os = "macos"),
                "Apple device and simulator builds require Xcode on macOS"
            );
        }
        if let Some(target) = p.rust_target() {
            super::tools::ensure_rust_target(target)?;
        }
        let artifact = match platform {
            Platform::Android | Platform::Ohos => super::mobile::build(self, &p)?,
            Platform::Ios | Platform::Tvos | Platform::Watchos => super::apple::package(self, &p)?,
            Platform::MpWechat => super::mp_wechat::build(self, &p)?,
            Platform::Web => super::web::web(self, &p)?,
            Platform::Macos | Platform::Linux | Platform::Windows | Platform::Freebsd => {
                super::desktop::build(self, &p)?
            }
        };
        if !self.quiet {
            println!("Built {}", artifact.display());
        }
        Ok(Artifact {
            project: p,
            path: artifact,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn declaring_platforms_does_not_turn_a_library_into_an_app() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let metadata = r#"[package]
name = "notes"
[package.metadata.maui]
platforms = ["ios", "web"]
"#;
        let read = |text: &str| application_platforms(root, &text.parse::<toml::Table>()?);
        assert!(read(metadata).is_err());
        let selected = Some(BTreeSet::from([Platform::Ios, Platform::Web]));
        assert_eq!(
            read(&format!(
                "{metadata}[[bin]]\nname = 'notes'\npath = 'app.rs'"
            ))?,
            selected
        );
        fs::create_dir(root.join("src"))?;
        fs::write(root.join("src/main.rs"), "fn main() {}")?;
        assert_eq!(read(metadata)?, selected);
        assert!(read(&metadata.replace("[package]", "[package]\nautobins = false")).is_err());
        assert!(read(&format!("{metadata}[package.metadata.maui.plugin]")).is_err());
        for invalid in ["[]", "['ios', 'ios']", "['bad']", "[1]", "'ios'"] {
            assert!(
                read(&metadata.replace(r#"["ios", "web"]"#, invalid)).is_err(),
                "{invalid}"
            );
        }
        Ok(())
    }

    #[test]
    fn only_shipping_assets_reach_publish_directories() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let src = temp.path().join("platform");
        fs::create_dir_all(src.join("Assets"))?;
        for file in [
            "index.html",
            "worker.js",
            "Assets/icon.png",
            "Assets/source.rs",
            "bundle.p12",
            "key.pem",
            "Cargo.toml",
            "package.json",
        ] {
            fs::write(src.join(file), b"data")?;
        }
        for (kind, files) in [
            (Platform::Web, HostFiles::Web),
            (Platform::Windows, HostFiles::Msix),
        ] {
            let out = temp.path().join(kind.name());
            copy_tree(&src, &out, files)?;
            assert!(out.join("Assets/icon.png").is_file());
            for private in [
                "Assets/source.rs",
                "bundle.p12",
                "key.pem",
                "Cargo.toml",
                "package.json",
            ] {
                assert!(!out.join(private).exists(), "{kind:?} included {private}");
            }
            assert_eq!(out.join("worker.js").is_file(), kind == Platform::Web);
        }
        Ok(())
    }
}
