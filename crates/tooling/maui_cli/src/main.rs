mod dependencies;
mod platform;
mod plugin;
mod release;
use plugin::Layout;

use maui_build::{Build, DEFAULT_PROJECT_VERSION, Platform};

use anyhow::{Context, Result, ensure};
use clap::{Parser, Subcommand, ValueEnum};
use std::{
    env,
    ffi::OsString,
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
};

#[derive(Parser)]
#[command(name = "maui", version, about = "Create, build and run MAUI projects")]
struct Cli {
    #[command(subcommand)]
    command: Action,
}

#[derive(Subcommand)]
enum Action {
    /// Create an application or a Rust service plugin.
    #[command(
        visible_alias = "new",
        after_help = "Examples:\n  maui create my_app\n  maui create -t plugin device_info\n  maui create . --name my_app"
    )]
    Create {
        /// New or empty directory. Use . for the working directory.
        directory: PathBuf,
        /// Generate an application or plugin.
        #[arg(short, long, value_enum, default_value_t = Template::App)]
        template: Template,
        /// Comma-separated target platforms for the app or plugin.
        #[arg(long, value_enum, value_delimiter = ',')]
        platforms: Vec<Platform>,
        /// Add SwiftPM, Kotlin/JNI and OpenHarmony NDK code on selected platforms.
        #[arg(long)]
        native: bool,
        /// Split a plugin into a public crate, an interface and target-specific crates.
        #[arg(long)]
        federated: bool,
        /// Override the package name inferred from the directory.
        #[arg(long)]
        name: Option<String>,
        /// Use a local MAUI checkout instead of the default dependencies (also MAUI_SDK).
        #[arg(long)]
        sdk: Option<PathBuf>,
    },
    /// Manage platform files and check plugin requirements.
    #[command(subcommand, visible_alias = "platforms")]
    Platform(platform::Action),
    /// Add a crate or plugin. Keep its public API on all targets by default.
    #[command(
        after_help = "Examples:\n  maui add serde --features derive\n  maui add --path ../phone_info\n  maui add --path ../camera --platforms=android,ios,ohos"
    )]
    Add(dependencies::Add),
    /// Remove a dependency by its Cargo name or alias.
    Remove(dependencies::Remove),
    /// Update dependencies in Cargo.lock. Accepts cargo update arguments.
    Update {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<OsString>,
    },
    /// Set a plugin version and synchronize its workspace dependencies.
    Version { version: semver::Version },
    /// Check or publish a plugin workspace in dependency order.
    Publish(release::Publish),
    /// Show the plugin support matrix or inspect one target.
    #[command(visible_alias = "plugin")]
    Plugins {
        #[arg(long, value_enum)]
        platform: Option<Platform>,
        /// Target deployment version or API level.
        #[arg(long)]
        min_version: Option<String>,
        /// Inspect the HarmonyOS smartwatch package.
        #[arg(long)]
        wearable: bool,
        #[arg(long)]
        json: bool,
        /// Include optional dependencies activated by these Cargo features.
        #[arg(long, value_delimiter = ',')]
        features: Vec<String>,
        /// Write Android or WeChat host sources to a new directory.
        #[arg(long)]
        export: Option<PathBuf>,
    },
    /// Build an application or library.
    Build(Build),
    /// Run on a target or pass options through to cargo run.
    #[command(
        after_help = "Examples:\n  maui run android -d emulator-5554\n  maui run ios\n  maui run ios --physical -d DEVICE\n  maui run desktop --hot\n  maui run --release"
    )]
    Run {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<OsString>,
    },
    /// Check installed development tools.
    Doctor {
        #[arg(value_enum)]
        platform: Option<Platform>,
    },
    /// List attached devices.
    #[command(visible_alias = "device")]
    Devices {
        #[arg(value_enum)]
        platform: Option<Platform>,
    },
    /// List installed emulators and simulators.
    #[command(visible_alias = "emulator")]
    Emulators {
        #[arg(value_enum)]
        platform: Option<Platform>,
    },
    /// Stream logs from a device.
    #[command(visible_alias = "log")]
    Logs {
        #[arg(value_enum)]
        platform: Platform,
        #[arg(short = 'd', long)]
        device: Option<String>,
    },
    /// Generate a Mini Program preview QR code using miniprogram-ci.
    Preview {
        platform: Platform,
        #[arg(long, value_delimiter = ',')]
        features: Vec<String>,
    },
    /// Upload a Mini Program development version. Does not submit for review.
    Upload {
        platform: Platform,
        #[arg(long)]
        version: String,
        #[arg(long, value_delimiter = ',')]
        features: Vec<String>,
    },
}

#[derive(Parser)]
#[command(name = "maui run")]
struct RunArgs {
    #[command(flatten)]
    build: Build,
    #[arg(short = 'd', long)]
    device: Option<String>,
    /// Start the desktop debug hot reload server (requires dx).
    #[arg(long)]
    hot: bool,
    /// Sign and install on a physical iPhone or iPad. Requires -d.
    #[arg(long, requires = "device")]
    physical: bool,
}

#[derive(Clone, Copy, ValueEnum)]
enum Template {
    App,
    Plugin,
}

fn main() -> Result<ExitCode> {
    match Cli::parse().command {
        Action::Create {
            directory,
            template,
            platforms,
            native,
            federated,
            name,
            sdk,
        } => {
            let sdk = sdk.or_else(|| env::var_os("MAUI_SDK").map(PathBuf::from));
            let source = dependency_source(sdk, Path::new(env!("CARGO_MANIFEST_DIR")))?;
            create(
                &directory,
                template,
                name,
                source,
                &platforms,
                if native {
                    Implementation::Native
                } else {
                    Implementation::Rust
                },
                if federated {
                    Layout::Federated
                } else {
                    Layout::Single
                },
            )?;
        }
        Action::Platform(action) => action.execute()?,
        Action::Add(add) => return run_command(&mut add.command()?),
        Action::Remove(remove) => return run_command(&mut remove.command()?),
        Action::Update { args } => {
            return run_command(Command::new("cargo").arg("update").args(args));
        }
        Action::Version { version } => release::version(&version)?,
        Action::Publish(options) => return options.run(),
        Action::Plugins {
            platform,
            min_version,
            wearable,
            json,
            export,
            features,
        } => {
            maui_build::list_plugins(
                platform,
                min_version.as_deref(),
                wearable,
                json,
                export.as_deref(),
                &features,
            )?;
        }
        Action::Build(options) => options.execute(false, None)?,
        Action::Run { args } => {
            if args
                .first()
                .and_then(|v| v.to_str())
                .is_some_and(|s| !s.starts_with('-') || s == "--hot")
            {
                let options =
                    RunArgs::parse_from(std::iter::once(OsString::from("maui run")).chain(args));
                if options.hot {
                    ensure!(
                        options.build.target.0.is_none()
                            && !options.build.release
                            && !options.physical
                            && !options.build.threads
                            && !options.build.wearable
                            && options.build.format.is_none()
                            && options.device.is_none(),
                        "hot reload requires a desktop debug build"
                    );
                    let mut features = options.build.features;
                    features.push("maui/hot-reload".into());
                    return run_command(Command::new("dx").args([
                        "serve",
                        "--hot-patch",
                        "--features",
                        &features.join(","),
                    ]));
                }
                let mut build = options.build;
                if options.physical {
                    ensure!(
                        build
                            .target
                            .0
                            .and_then(Platform::apple_device_target)
                            .is_some()
                            && build.format.is_none(),
                        "--physical requires an ios, tvos or watchos target and -d <id>"
                    );
                    build.format = Some(maui_build::Format::Ipa);
                }
                build.execute(true, options.device.as_deref())?;
            } else {
                return run_command(Command::new("cargo").arg("run").args(args));
            }
        }
        Action::Doctor { platform } => maui_build::doctor(platform)?,
        Action::Devices { platform } => maui_build::devices(platform, false)?,
        Action::Emulators { platform } => maui_build::devices(platform, true)?,
        Action::Logs { platform, device } => maui_build::logs(platform, device.as_deref())?,
        Action::Preview { platform, features } => {
            maui_build::mp_wechat_ci(platform, None, features)?
        }
        Action::Upload {
            platform,
            version,
            features,
        } => maui_build::mp_wechat_ci(platform, Some(version), features)?,
    }
    Ok(ExitCode::SUCCESS)
}

#[expect(
    clippy::disallowed_methods,
    reason = "the CLI waits for the child process to finish"
)]
fn run_command(command: &mut Command) -> Result<ExitCode> {
    let status = command.status().with_context(|| {
        format!(
            "could not start {}",
            command.get_program().to_string_lossy()
        )
    })?;
    Ok(ExitCode::from(status.code().unwrap_or(1) as u8))
}

struct PackageName(String);

impl PackageName {
    fn parse(name: String) -> Result<Self> {
        const RESERVED: &str = "as async await break const continue crate dyn else enum extern false fn \
            for gen if impl in let loop match mod move mut pub ref return self Self static struct super \
            trait true type unsafe use where while abstract become box do final macro override priv \
            try typeof unsized virtual yield test core std alloc proc_macro build deps examples incremental \
            maui maui_plugin maui_platform maui_platform_mp_wechat maui_build maui_cli";
        let ident = name.replace('-', "_");
        ensure!(
            ident != "_"
                && ident
                    .as_bytes()
                    .first()
                    .is_some_and(|b| !b.is_ascii_digit())
                && ident
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_')
                && !name.starts_with('-')
                && !RESERVED.split_whitespace().any(|word| word == ident),
            "invalid or reserved Rust package name {name:?}. Use --name with letters, digits, '-' or '_'"
        );
        Ok(Self(name))
    }
}

enum DependencySource {
    Checkout(std::collections::BTreeMap<String, (PathBuf, String)>),
    Registry,
}

impl DependencySource {
    fn dependency_from(&self, base: &Path, package: &str) -> Result<String> {
        match self {
            DependencySource::Checkout(crates) => {
                let (target, version) = crates.get(package).context("missing SDK dependency")?;
                Ok(format!(
                    "path = {}, version = {}",
                    dependency_path(base, target)?,
                    toml::Value::String(version.clone())
                ))
            }
            DependencySource::Registry => {
                let minimum = if package == "maui_plugin" {
                    plugin::SDK_MINIMUM
                } else {
                    env!("CARGO_PKG_VERSION")
                };
                Ok(format!(r#"version = ">={minimum}""#))
            }
        }
    }
}

fn dependency_source(sdk: Option<PathBuf>, manifest_dir: &Path) -> Result<DependencySource> {
    // A packaged CLI is installed outside the source workspace.
    let root = match sdk {
        Some(root) => root,
        None if manifest_dir.ends_with("crates/tooling/maui_cli") => manifest_dir.join("../../.."),
        None => return Ok(DependencySource::Registry),
    };
    let root = root.canonicalize()?;
    let manifest = fs::read_to_string(root.join("Cargo.toml"))
        .with_context(|| format!("missing MAUI workspace in {}", root.display()))?
        .parse::<toml::Table>()?;
    let dependencies = manifest
        .get("workspace")
        .and_then(|w| w.get("dependencies"))
        .context("expected MAUI workspace dependencies")?;
    let mut crates = std::collections::BTreeMap::new();
    for name in ["maui", "maui_platform", "maui_plugin", "maui_build"] {
        let relative = dependencies
            .get(name)
            .and_then(|d| d.get("path"))
            .and_then(toml::Value::as_str)
            .with_context(|| format!("missing {name} in the MAUI workspace"))?;
        let path = root.join(relative);
        ensure!(
            path.join("Cargo.toml").is_file(),
            "missing {name} at {}",
            path.display()
        );
        let requirement = dependencies[name]
            .get("version")
            .and_then(toml::Value::as_str)
            .with_context(|| format!("missing version requirement for {name}"))?;
        crates.insert(name.to_owned(), (path, requirement.to_owned()));
    }
    Ok(DependencySource::Checkout(crates))
}

// Keep sibling projects portable. On different Windows drives Cargo needs the absolute path.
fn dependency_path(base: &Path, target: &Path) -> Result<String> {
    let path = base
        .ancestors()
        .enumerate()
        .find_map(|(up, parent)| {
            let rest = target.strip_prefix(parent).ok()?;
            let mut relative = PathBuf::new();
            for _ in 0..up {
                relative.push("..");
            }
            Some(relative.join(rest))
        })
        .unwrap_or_else(|| target.to_owned());
    let text = path.to_str().context("Cargo paths must be valid UTF-8")?;
    Ok(toml::Value::String(text.to_owned()).to_string())
}

fn write_new(root: &Path, relative: &str, content: &str) -> Result<()> {
    let file = root.join(relative);
    File::create_new(&file)
        .and_then(|mut f| f.write_all(content.as_bytes()))
        .with_context(|| format!("could not create {}", file.display()))
}

#[derive(Clone, Copy, PartialEq)]
enum Implementation {
    Rust,
    Native,
}

fn create(
    directory: &Path,
    template: Template,
    name: Option<String>,
    source: DependencySource,
    platforms: &[Platform],
    implementation: Implementation,
    layout: Layout,
) -> Result<()> {
    let selected = if platforms.is_empty() {
        Platform::value_variants().to_vec()
    } else {
        platforms.to_vec()
    };
    ensure!(
        selected
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len()
            == selected.len(),
        "repeated platform"
    );
    ensure!(
        implementation == Implementation::Rust
            || (matches!(template, Template::Plugin)
                && selected.iter().any(|p| matches!(
                    p,
                    Platform::Ios
                        | Platform::Tvos
                        | Platform::Watchos
                        | Platform::Macos
                        | Platform::Android
                        | Platform::Ohos
                        | Platform::MpWechat
                ))),
        "--native requires a plugin targeting macos, ios, tvos, watchos, android, ohos or mp-wechat"
    );
    ensure!(
        layout == Layout::Single || matches!(template, Template::Plugin),
        "--federated requires a plugin"
    );
    let path = std::path::absolute(directory)?;
    let name = PackageName::parse(
        name.or_else(|| path.file_name()?.to_str().map(String::from))
            .context("specify a Rust package name using --name")?,
    )?;
    if path.exists() {
        ensure!(
            path.is_dir() && !path.is_symlink() && fs::read_dir(&path)?.next().is_none(),
            "{} must be a new or empty directory",
            path.display()
        );
    } else {
        fs::create_dir_all(&path)
            .with_context(|| format!("could not create {}", path.display()))?;
    }
    let path = path.canonicalize()?;
    let dependency = |package: &str| source.dependency_from(&path, package);
    fs::create_dir(path.join("src"))?;
    let mut workspace = String::from("[workspace]\n");
    let (deps, entry, content, next) = match template {
        Template::App => (
            format!(
                r#"maui = {{ {}, features = ["plugins"] }}
maui_platform = {{ {} }}

[build-dependencies]
maui_build = {{ {} }}"#,
                dependency("maui")?,
                dependency("maui_platform")?,
                dependency("maui_build")?
            ),
            "src/main.rs",
            include_str!("../templates/app.rs").replace("__IDENT__", &name.0.replace('-', "_")),
            if selected.iter().any(|p| p.name() == env::consts::OS) {
                "maui run".to_owned()
            } else if selected[0] == Platform::MpWechat {
                "maui build mp-wechat".to_owned()
            } else {
                format!("maui run {}", selected[0].name())
            },
        ),
        Template::Plugin => {
            let files = plugin::files(
                &path,
                &selected,
                &name,
                implementation,
                layout,
                &dependency("maui_plugin")?,
            )?;
            workspace = files.workspace;
            (
                files.dependencies,
                "src/lib.rs",
                files.lib,
                if layout == Layout::Federated {
                    "cargo test --workspace".to_owned()
                } else {
                    "cargo test".to_owned()
                },
            )
        }
    };
    let app_metadata = if matches!(template, Template::App) {
        let targets = selected
            .iter()
            .map(|p| format!("{:?}", p.name()))
            .collect::<Vec<_>>()
            .join(", ");
        let mut settings = format!("\n[package.metadata.maui]\nplatforms = [{targets}]\n");
        if selected.iter().any(|p| *p != Platform::MpWechat) {
            settings.push_str("icon = \"assets/icon.png\"\n");
        }
        if selected.iter().any(|p| p.is_desktop()) {
            settings.push_str("\n[package.metadata.maui.window]\nwidth = 500\nheight = 500\n");
        }
        settings
    } else {
        String::new()
    };
    let release = match layout {
        Layout::Single => format!("version = {DEFAULT_PROJECT_VERSION:?}\npublish = false"),
        Layout::Federated => "version.workspace = true\npublish.workspace = true".to_owned(),
    };
    let manifest = format!(
        r#"[package]
name = "{}"
{release}
edition = "2024"
{app_metadata}
[dependencies]
{deps}

{workspace}"#,
        name.0
    );

    if matches!(template, Template::App) {
        maui_build::scaffold(&path, &name.0, DEFAULT_PROJECT_VERSION, &selected)?;
        write_new(&path, "src/ui.rs", include_str!("../templates/ui.rs"))?;
        write_new(&path, "src/lib.rs", include_str!("../templates/lib.rs"))?;
        write_new(&path, "build.rs", include_str!("../templates/build.rs"))?;
        fs::create_dir(path.join(".cargo"))?;
        write_new(
            &path,
            ".cargo/config.toml",
            include_str!("../templates/config.toml"),
        )?;
    }
    write_new(&path, entry, &content)?;
    write_new(
        &path,
        ".gitignore",
        "**/target/\n/build/\n**/.gradle/\n**/.hvigor/\n**/oh_modules/\n**/node_modules/\n**/local.properties\n**/build/\n*.p12\n*.jks\n*.mobileprovision\n*.p7b\n*.key\n",
    )?;
    write_new(&path, "Cargo.toml", &manifest)?;
    println!("Created {} in {}.", name.0, directory.display());
    if directory != Path::new(".") {
        println!("  cd {:?}", directory);
    }
    println!("  {next}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packaged_cli_uses_framework_and_independent_plugin_minimums() -> Result<()> {
        let root = tempfile::tempdir()?;
        let package = root
            .path()
            .join(format!("maui_cli-{}", env!("CARGO_PKG_VERSION")));
        let version = format!(">={}", env!("CARGO_PKG_VERSION"));
        for (name, template, crates) in [
            ("my_app", Template::App, &["maui", "maui_platform"][..]),
            ("device_info", Template::Plugin, &["maui_plugin"][..]),
        ] {
            let project = root.path().join(name);
            create(
                &project,
                template,
                None,
                dependency_source(None, &package)?,
                &[],
                Implementation::Rust,
                Layout::Single,
            )?;
            let manifest =
                fs::read_to_string(project.join("Cargo.toml"))?.parse::<toml::Table>()?;
            assert_eq!(manifest["package"]["version"].as_str(), Some("0.1.0"));
            if name == "my_app" {
                assert!(manifest["dependencies"].get("maui_plugin").is_none());
                assert_eq!(
                    manifest["build-dependencies"]["maui_build"]["version"].as_str(),
                    Some(version.as_str())
                );
            }
            for &package in crates {
                let dependency = &manifest["dependencies"][package];
                let expected = if package == "maui_plugin" {
                    ">=0.9.3"
                } else {
                    &version
                };
                assert_eq!(dependency["version"].as_str(), Some(expected));
                assert!(dependency.get("path").is_none());
            }
        }
        Ok(())
    }

    #[test]
    fn local_sdk_has_its_own_minimum_independent_of_the_cli() -> Result<()> {
        let root = tempfile::tempdir()?;
        let mut workspace = String::from("[workspace.dependencies]\n");
        for name in ["maui", "maui_platform", "maui_plugin", "maui_build"] {
            let dir = root.path().join(name);
            fs::create_dir(&dir)?;
            fs::write(dir.join("Cargo.toml"), "")?;
            let minimum = if name == "maui_plugin" {
                "2.3.4"
            } else {
                "1.2.3"
            };
            workspace.push_str(&format!(
                "{name} = {{ path = {name:?}, version = \">={minimum}\" }}\n"
            ));
        }
        fs::write(root.path().join("Cargo.toml"), workspace)?;
        let source = dependency_source(Some(root.path().to_owned()), root.path())?;
        for (package, requirement) in [("maui", ">=1.2.3"), ("maui_plugin", ">=2.3.4")] {
            let dep = source.dependency_from(root.path(), package)?;
            let table = format!("dep = {{ {dep} }}").parse::<toml::Table>()?;
            assert_eq!(table["dep"]["version"].as_str(), Some(requirement));
        }
        Ok(())
    }
}
