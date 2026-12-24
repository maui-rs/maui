mod clean;
mod create;
mod dependencies;
mod platform;
mod plugin;
mod preview;
mod release;
mod reload;
mod run;

use maui_build::Platform;

use anyhow::{Context, Result, ensure};
use clap::{Parser, Subcommand};
use std::{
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

#[derive(clap::Args)]
struct CargoArgs {
    /// Options for the corresponding Cargo command.
    #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
    args: Vec<OsString>,
}

#[derive(Subcommand)]
enum Action {
    /// Create a MAUI app, library or platform service plugin.
    #[command(
        visible_alias = "new",
        after_help = "Examples:\n  maui new my_app\n  maui new my_app --org com.example --platforms android,ios\n  maui new --empty my_app\n  maui new my_list --sample uniform_list\n  maui new -t package my_controls\n  maui new -t plugin device_info\n  maui new . --name my_app"
    )]
    Create(create::Create),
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
    /// Check the current package or workspace with cargo check.
    Check(CargoArgs),
    /// Run Rust tests. Arguments after -- go to the test harness.
    Test(CargoArgs),
    /// Format project sources with cargo fmt.
    Fmt(CargoArgs),
    /// Run cargo clippy on the project.
    Clippy(CargoArgs),
    /// Remove Cargo artifacts and MAUI-generated directories. Keep unmarked files.
    Clean(clean::Clean),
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
    /// Build a desktop project or package an app for a platform.
    #[command(
        after_help = "Examples:\n  maui build --release\n  maui build web --release --base-href /examples/material_ui/\n  maui build android --format aab\n  maui build mp-wechat --watch\n  maui build --example hello_world"
    )]
    Build {
        #[command(flatten)]
        options: run::BuildArgs,
        /// Rebuild when local sources or assets change.
        #[arg(long, short = 'w')]
        watch: bool,
    },
    /// Run on a platform or device. Without a target, run the local Cargo project.
    #[command(
        after_help = "In a debug terminal, press r or R to rebuild and restart, h for help, or q to quit. Restarting resets in-memory state.\n\nExamples:\n  maui run\n  maui run -d macos\n  maui run -d edge\n  maui run -d chrome\n  maui run -d web --web-port 9090\n  maui run -d emulator-5554\n  maui run android -d emulator-5554\n  maui run ios --physical -d DEVICE\n  maui run --manifest-path example/Cargo.toml\n  maui run --example hello_world"
    )]
    Run(run::Run),
    /// Check installed development tools.
    Doctor {
        #[arg(value_enum)]
        platform: Option<Platform>,
    },
    /// List local targets, installed browsers, connected devices and running Apple simulators.
    #[command(visible_alias = "device")]
    Devices {
        #[arg(value_enum)]
        platform: Option<Platform>,
        /// Print a machine-readable device list.
        #[arg(long)]
        json: bool,
    },
    /// List installed emulators and simulators.
    #[command(visible_alias = "emulator")]
    Emulators {
        #[arg(value_enum)]
        platform: Option<Platform>,
    },
    /// Stream Android, HarmonyOS or Apple simulator logs by platform or device ID.
    #[command(
        visible_alias = "log",
        after_help = "Examples:\n  maui logs android\n  maui logs -d emulator-5554\n  maui logs ios -d SIMULATOR"
    )]
    Logs {
        #[arg(value_enum, required_unless_present = "device")]
        platform: Option<Platform>,
        #[arg(
            short = 'd',
            long,
            visible_alias = "device-id",
            value_name = "PLATFORM_OR_ID"
        )]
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

fn main() -> Result<ExitCode> {
    let args = std::env::args_os().collect::<Vec<_>>();
    let cli = match Cli::try_parse_from(&args) {
        Ok(cli) => cli,
        Err(e)
            if e.kind() == clap::error::ErrorKind::UnknownArgument
                && args.get(1).is_some_and(|a| a == "run")
                && args
                    .iter()
                    .skip(2)
                    .take_while(|a| *a != "--")
                    .any(|a| a == "-R" || a == "--reload") =>
        {
            anyhow::bail!(
                "start with `maui run` and press r or R in the terminal after the app starts"
            )
        }
        Err(e)
            if e.kind() == clap::error::ErrorKind::UnknownArgument
                && args.get(1).is_some_and(|a| a == "run" || a == "build")
                && run::cargo_passthrough(&args[2..]) =>
        {
            return run_command(Command::new("cargo").args(&args[1..]));
        }
        Err(e) => e.exit(),
    };
    match cli.command {
        Action::Create(options) => options.run()?,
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
        Action::Build { options, watch } => return options.execute(watch),
        Action::Clean(clean) => return clean.execute(),
        Action::Check(_) | Action::Test(_) | Action::Fmt(_) | Action::Clippy(_) => {
            // Preserve the separator when -- is the first argument to cargo test.
            return run_command(Command::new("cargo").args(&args[1..]));
        }
        Action::Run(options) => return options.execute(),
        Action::Doctor { platform } => maui_build::doctor(platform)?,
        Action::Devices { platform, json } => {
            let devices = maui_build::devices(platform)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&devices)?);
            } else if devices.is_empty() {
                println!("No devices found.");
            } else {
                for device in devices {
                    if device.id == device.platform.name() || device.platform == Platform::Web {
                        println!("{}  {}", device.id, device.name);
                    } else {
                        println!(
                            "{}  {}  {}  {}",
                            device.id,
                            device.platform.name(),
                            device.name,
                            device.state
                        );
                    }
                }
            }
        }
        Action::Emulators { platform } => maui_build::emulators(platform)?,
        Action::Logs { platform, device } => run::logs(platform, device.as_deref())?,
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
            ("my_app", "app", &["maui", "maui_platform"][..]),
            ("my_controls", "package", &["maui"][..]),
            ("device_info", "plugin", &["maui_plugin"][..]),
        ] {
            let project = root.path().join(name);
            let cli =
                Cli::try_parse_from(["maui", "new", "-t", template, project.to_str().unwrap()])?;
            let Action::Create(options) = cli.command else {
                unreachable!()
            };
            options.generate(&dependency_source(None, &package)?)?;
            if template != "app" {
                let example = fs::read_to_string(project.join("example/Cargo.toml"))?
                    .parse::<toml::Table>()?;
                assert_eq!(example["dependencies"][name]["path"].as_str(), Some(".."));
                for dep in ["maui", "maui_platform"] {
                    let d = &example["dependencies"][dep];
                    assert!(d.get("path").is_none());
                    assert_eq!(d["version"].as_str(), Some(version.as_str()));
                }
            }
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
                    ">=0.9.4"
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
