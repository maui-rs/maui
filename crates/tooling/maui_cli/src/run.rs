use super::{preview, reload, run_command};
use anyhow::{Context, Result, ensure};
use clap::{Args, ValueEnum};
use maui_build::{Browser, Build, Device, Format, Platform};
use std::{
    env,
    ffi::OsString,
    io::{self, IsTerminal},
    net::{IpAddr, Ipv4Addr},
    path::{Path, PathBuf},
    process::{Command, ExitCode},
    str::FromStr,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Target {
    Desktop,
    Platform(Platform),
}

impl FromStr for Target {
    type Err = anyhow::Error;
    fn from_str(name: &str) -> Result<Self> {
        if name == "desktop" {
            return Ok(Self::Desktop);
        }
        Platform::from_str(name, false)
            .map(Self::Platform)
            .map_err(|_| anyhow::anyhow!("unknown MAUI platform: {name}"))
    }
}

#[derive(Args)]
pub(super) struct BuildArgs {
    /// desktop (default), macos, windows, linux, freebsd, ios, tvos, watchos, android, ohos, web or mp-wechat.
    #[arg(value_name = "PLATFORM")]
    target: Option<Target>,
    #[command(flatten)]
    options: Build,
    /// Select an app from another directory, e.g. example/Cargo.toml.
    #[arg(long, value_name = "PATH")]
    manifest_path: Option<PathBuf>,
    /// Select a Cargo example on the local desktop.
    #[arg(long, value_name = "NAME", conflicts_with = "bin")]
    example: Option<String>,
    /// Select a local binary.
    #[arg(long, value_name = "NAME")]
    bin: Option<String>,
    /// Select a Cargo workspace package on the local desktop.
    #[arg(short = 'p', long, value_name = "NAME")]
    package: Option<String>,
}

impl BuildArgs {
    fn platform(&self) -> Option<Platform> {
        match self.target? {
            Target::Desktop => None,
            Target::Platform(platform) => Some(platform),
        }
    }

    fn prepare(&mut self) -> Result<()> {
        let platform = self.platform();
        self.options.validate(platform)?;
        ensure!(
            platform.is_none()
                || (self.example.is_none() && self.bin.is_none() && self.package.is_none()),
            "--example, --bin and --package select local Cargo targets. Use --manifest-path for a platform app"
        );
        if platform.is_some()
            && let Some(path) = self.manifest_path.take()
        {
            ensure!(
                path.file_name().is_some_and(|f| f == "Cargo.toml") && path.is_file(),
                "expected a platform application Cargo.toml at {}",
                path.display()
            );
            // All native tools, plugin discovery and the watcher use the app root.
            env::set_current_dir(
                path.canonicalize()?
                    .parent()
                    .context("missing manifest directory")?,
            )?;
        }
        Ok(())
    }

    fn cargo(&self, verb: &str) -> Command {
        let mut cmd = self
            .options
            .cargo_with_manifest(verb, self.manifest_path.as_deref());
        for (name, value) in [
            ("--package", &self.package),
            ("--example", &self.example),
            ("--bin", &self.bin),
        ] {
            if let Some(value) = value {
                cmd.arg(name).arg(value);
            }
        }
        cmd
    }

    fn watch(&self) -> reload::Inputs<'_> {
        reload::Inputs {
            manifest: self.manifest_path.as_deref(),
            options: &self.options,
            platform: self.platform(),
            example: self.example.is_some(),
        }
    }

    pub(super) fn execute(mut self, watch: bool) -> Result<ExitCode> {
        self.prepare()?;
        let build = || {
            if let Some(platform) = self.platform() {
                self.options.package(platform, false)?;
                Ok(ExitCode::SUCCESS)
            } else {
                run_command(&mut self.cargo("build"))
            }
        };
        if watch {
            return reload::watch(self.watch(), || {
                ensure!(build()? == ExitCode::SUCCESS, "build failed");
                Ok(())
            });
        }
        build()
    }
}

#[derive(Args)]
pub(super) struct Run {
    #[command(flatten)]
    build: BuildArgs,
    #[arg(skip)]
    browser: Option<Browser>,
    /// Platform, browser (edge, chrome, web-server) or device ID from maui devices.
    #[arg(
        short = 'd',
        long = "device-id",
        alias = "device",
        value_name = "PLATFORM_OR_ID"
    )]
    device: Option<String>,
    /// Build a debug version (default).
    #[arg(long, conflicts_with = "release")]
    debug: bool,
    /// Enable run keys (on by default in a debug terminal).
    #[arg(long, conflicts_with_all = ["no_hot", "release"])]
    hot: bool,
    /// Disable run keys and leave standard input available to the app.
    #[arg(long)]
    no_hot: bool,
    /// Sign and install on an Apple device. Requires -d ID.
    #[arg(long, requires = "device")]
    physical: bool,
    /// Web preview port (defaults to 8080 if available, 0 picks a free port).
    #[arg(long)]
    web_port: Option<u16>,
    /// Web preview bind address (defaults to 127.0.0.1).
    #[arg(long, value_parser = address, value_name = "IP")]
    web_hostname: Option<IpAddr>,
    /// Arguments to pass to the desktop app after --.
    #[arg(last = true, value_name = "APP_ARGS")]
    args: Vec<OsString>,
}

fn address(value: &str) -> Result<IpAddr> {
    if value == "localhost" {
        Ok(Ipv4Addr::LOCALHOST.into())
    } else {
        value.parse().context("expected an IP address or localhost")
    }
}

fn find_device(id: &str, list: Vec<Device>) -> Result<Device> {
    let mut matches = list.into_iter().filter(|device| {
        device.id == id
            || (device.platform.apple_device_target().is_some()
                && device.id.eq_ignore_ascii_case(id))
    });
    let device = matches.next().with_context(|| {
        format!("unknown device {id:?}. Check `maui devices` or use `maui run PLATFORM -d ID`")
    })?;
    ensure!(
        matches.next().is_none(),
        "ambiguous device {id:?}. Specify the platform with `maui run PLATFORM -d ID`"
    );
    ensure!(
        !matches!(
            device.state.as_str(),
            "offline" | "unauthorized" | "bootloader" | "recovery"
        ),
        "device {id} is {}",
        device.state
    );
    Ok(device)
}

pub(super) fn logs(platform: Option<Platform>, id: Option<&str>) -> Result<()> {
    if let Some(id) = id {
        ensure!(!id.trim().is_empty(), "expected a platform or device ID");
    }
    if let Some(platform) = platform {
        return maui_build::logs(platform, id);
    }
    let id = id.context("specify a platform or -d ID")?;
    if let Ok(platform) = Platform::from_str(id, false) {
        return maui_build::logs(platform, None);
    }
    ensure!(
        Browser::from_id(id).is_none() && id != "web-server",
        "use the browser developer console for Web logs"
    );
    let device = find_device(id, maui_build::devices(None)?)?;
    ensure!(
        device.platform.apple_device_target().is_none() || device.simulator,
        "Apple logs require a simulator"
    );
    maui_build::logs(device.platform, Some(&device.id))
}

impl Run {
    fn hot_enabled(&self, terminal: bool) -> bool {
        !self.build.options.release && !self.no_hot && (terminal || self.hot)
    }

    fn prepare(&mut self) -> Result<()> {
        if let Some(value) = self.device.as_deref() {
            ensure!(!value.trim().is_empty(), "expected a platform or device ID");
            let browser = Browser::from_id(value);
            if (self.build.target.is_none() || self.build.platform() == Some(Platform::Web))
                && (browser.is_some() || value == "web-server")
            {
                self.build.target = Some(Target::Platform(Platform::Web));
                self.browser = browser;
                self.device = None;
            } else if self.build.target.is_none() {
                if let Ok(target) = value.parse::<Target>() {
                    self.build.target = Some(target);
                    self.device = None;
                } else {
                    let device = find_device(value, maui_build::devices(None)?)?;
                    self.build.target = Some(Target::Platform(device.platform));
                    if device.platform.apple_device_target().is_some() {
                        ensure!(
                            !self.physical || !device.simulator,
                            "--physical requires an Apple device"
                        );
                        self.physical = !device.simulator;
                    }
                    self.device = Some(device.id);
                }
            }
        }
        let platform = self.build.platform();
        let options = &mut self.build.options;
        ensure!(
            self.device.is_none()
                || matches!(
                    platform,
                    Some(
                        Platform::Ios
                            | Platform::Tvos
                            | Platform::Watchos
                            | Platform::Android
                            | Platform::Ohos
                    )
                ),
            "choose a matching device from `maui devices`. Web accepts -d edge, -d chrome or -d web-server"
        );
        ensure!(
            (self.web_port.is_none() && self.web_hostname.is_none())
                || platform == Some(Platform::Web),
            "--web-port and --web-hostname require web"
        );
        ensure!(
            self.args.is_empty() || platform.is_none_or(Platform::is_desktop),
            "arguments after -- require a desktop app"
        );
        if self.physical {
            ensure!(
                platform.and_then(Platform::apple_device_target).is_some()
                    && self.device.is_some()
                    && options.format.is_none_or(|f| f == Format::Ipa),
                "--physical requires an ios, tvos or watchos target and -d ID"
            );
            options.format = Some(Format::Ipa);
        }
        ensure!(
            options.format != Some(Format::Ipa) || self.device.is_some(),
            "supply an Apple device ID with -d"
        );
        self.build.prepare()
    }

    pub(super) fn execute(mut self) -> Result<ExitCode> {
        self.prepare()?;
        let platform = self.build.platform();
        let options = &self.build.options;
        let browser = self.browser.map(Browser::executable).transpose()?;
        let preview = |root: &Path| {
            preview::Preview::bind(
                root,
                options.base_href.as_ref(),
                self.web_hostname,
                self.web_port,
                options.threads,
                browser.as_deref(),
            )
        };
        if self.hot_enabled(io::stdin().is_terminal()) {
            let mut server: Option<preview::Live> = None;
            let mut opened = false;
            return reload::run(options.quiet, |desktop| {
                let Some(platform) = platform else {
                    let exe = reload::executable(self.build.cargo("build"))?;
                    return desktop.restart(&exe, &self.args);
                };
                let app = options.package(platform, true)?;
                if platform.is_desktop() {
                    desktop.restart(&app.desktop_executable()?, &self.args)?;
                } else if platform == Platform::Web {
                    if let Some(preview) = &server {
                        preview.refresh();
                    } else {
                        server = Some(preview(&app.path)?.live()?);
                    }
                } else if platform != Platform::MpWechat || !opened {
                    app.launch(self.device.as_deref(), &self.args)?;
                    opened = true;
                }
                Ok(())
            });
        }
        let Some(platform) = platform else {
            let mut cmd = self.build.cargo("run");
            if !self.args.is_empty() {
                cmd.arg("--").args(self.args);
            }
            return run_command(&mut cmd);
        };
        let app = options.package(platform, true)?;
        if platform == Platform::Web {
            preview(&app.path)?.serve()?;
        } else {
            app.launch(self.device.as_deref(), &self.args)?;
        }
        Ok(ExitCode::SUCCESS)
    }
}

// Forward other Cargo switches verbatim, without swallowing a MAUI target or reload flag.
pub(super) fn cargo_passthrough(args: &[OsString]) -> bool {
    if args.iter().take_while(|a| *a != "--").any(|a| {
        let value = a.to_string_lossy();
        let name = value.split('=').next().unwrap_or_default();
        matches!(
            name,
            "--reload"
                | "--watch"
                | "--hot"
                | "--no-hot"
                | "--debug"
                | "--device"
                | "--device-id"
                | "--physical"
                | "--threads"
                | "--wearable"
                | "--base-href"
                | "--format"
                | "--web-port"
                | "--web-hostname"
                | "--output-dir"
        ) || name.starts_with("-d")
            || name.starts_with("-o")
            || name.starts_with("-R")
            || name == "-w"
    }) {
        return false;
    }
    // A Cargo selector can follow shared flags, but an unknown flag after
    // a positional platform must never start a local desktop app.
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let value = arg.to_string_lossy();
        let flag = value.split('=').next().unwrap_or_default();
        match flag {
            "--quiet" | "-q" | "-r" | "--release" | "--locked" | "--offline" => {}
            "--features" | "-F" if value == flag => {
                args.next();
            }
            "--features" | "-F" => {}
            flag if flag.starts_with("-F") => {}
            "--" => return false,
            _ => {
                return flag.starts_with('-');
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Action, Cli};
    use clap::Parser;

    #[test]
    fn command_tree_has_unique_options_and_groups() {
        use clap::CommandFactory;
        Cli::command().debug_assert();
    }

    fn parse(args: &[&str]) -> Result<Run> {
        let cli = Cli::try_parse_from(["maui", "run"].into_iter().chain(args.iter().copied()))?;
        let Action::Run(mut run) = cli.command else {
            unreachable!()
        };
        run.prepare()?;
        Ok(run)
    }

    #[test]
    fn platform_selectors_work_in_either_position() -> Result<()> {
        for &platform in Platform::value_variants() {
            for args in [
                vec!["--release", platform.name()],
                vec!["--release", "-d", platform.name()],
                vec!["--device-id", platform.name(), "-r"],
            ] {
                let run = parse(&args)?;
                assert_eq!(run.build.platform(), Some(platform));
                assert!(run.device.is_none());
                assert!(run.build.options.release);
            }
        }
        let web = parse(&[
            "--web-port",
            "0",
            "--base-href=/demo/",
            "--device=web",
            "--threads",
        ])?;
        assert_eq!(web.web_port, Some(0));
        assert_eq!(web.build.options.base_href.unwrap().as_str(), "/demo/");
        assert!(web.build.options.threads);
        let phone = parse(&["--physical", "-d", "serial", "ios"])?;
        assert_eq!(phone.device.as_deref(), Some("serial"));
        assert_eq!(phone.build.options.format, Some(Format::Ipa));
        let android = parse(&["-d", "emulator-5554", "android"])?;
        assert_eq!(android.device.as_deref(), Some("emulator-5554"));
        let desktop = parse(&["-d", "macos", "--", "-d", "app-flag"])?;
        assert_eq!(desktop.args, ["-d", "app-flag"]);
        Ok(())
    }

    #[test]
    fn browser_ids_select_web_without_querying_mobile_devices() -> Result<()> {
        for name in ["edge", "chrome"] {
            for args in [
                vec!["-d", name, "--web-port", "0"],
                vec!["web", "--device-id", name, "--base-href", "/app/"],
            ] {
                let run = parse(&args)?;
                assert_eq!(run.build.platform(), Some(Platform::Web));
                assert!(run.device.is_none());
                assert_eq!(run.browser.unwrap(), Browser::from_id(name).unwrap());
            }
        }
        for name in ["web", "web-server"] {
            let run = parse(&["-d", name])?;
            assert_eq!(run.build.platform(), Some(Platform::Web));
            assert!(run.device.is_none() && run.browser.is_none());
        }
        // Explicit mobile targets can still address devices with the same ID.
        let phone = parse(&["android", "-d", "edge"])?;
        assert_eq!(phone.device.as_deref(), Some("edge"));
        assert!(phone.browser.is_none());
        assert!(parse(&["macos", "-d", "edge"]).is_err());
        assert!(parse(&["-d", "edge", "--physical"]).is_err());
        assert!(parse(&["-d", "chrome", "--", "app-flag"]).is_err());
        Ok(())
    }

    #[test]
    fn debug_terminals_accept_run_keys_on_every_platform() -> Result<()> {
        for &platform in Platform::value_variants() {
            let name = platform.name();
            let run = parse(&["-d", name])?;
            assert!(run.hot_enabled(true), "{name}");
            assert!(!run.hot_enabled(false));
            assert!(parse(&[name, "--debug", "--hot"])?.hot_enabled(false));
            assert!(!parse(&[name, "--no-hot"])?.hot_enabled(true));
            assert!(!parse(&["--release", name])?.hot_enabled(true));
        }
        for name in ["desktop", "edge", "chrome", "web-server"] {
            assert!(parse(&["-d", name])?.hot_enabled(true));
        }
        let local = parse(&["--example", "demo", "--", "-R"])?;
        assert!(local.hot_enabled(true));
        assert_eq!(local.args, ["-R"]);
        assert_eq!(local.build.example.as_deref(), Some("demo"));
        for flag in ["-R", "--reload", "--watch"] {
            assert!(parse(&[flag]).is_err());
            assert!(!cargo_passthrough(&[flag.into()]));
        }
        assert!(parse(&["--release", "--hot"]).is_err());
        assert!(parse(&["--hot", "--no-hot"]).is_err());
        assert!(parse(&["--release", "--debug"]).is_err());
        assert!(parse(&["--bin", "demo", "-d", "macos"]).is_err());
        Ok(())
    }

    #[test]
    fn reject_conflicts_before_launching_a_toolchain() {
        for args in [
            &["web", "-d", "macos"][..],
            &["--base-href", "/app/", "ios"],
            &["--web-port", "8080", "-d", "macos"],
            &["-d", "web", "--physical"],
            &["-d", "ios", "--physical"],
            &["desktop", "-d", "web"],
            &["-d", "web", "--wearable"],
            &["--output-dir", "build", "android"],
            &["-d", "web", "--", "arg"],
            &["--threads", "macos"],
            &["--device", ""],
        ] {
            assert!(parse(args).is_err(), "{args:?}");
        }
    }

    #[test]
    fn ids_are_unambiguous_and_offline_devices_do_not_launch() -> Result<()> {
        let phone = |platform, state: &str| Device {
            platform,
            id: "same-id".into(),
            name: "Phone".into(),
            state: state.into(),
            simulator: false,
        };
        let android = || phone(Platform::Android, "device");
        assert_eq!(
            find_device("same-id", vec![android()])?.platform,
            Platform::Android
        );
        assert!(find_device("unknown", vec![android()]).is_err());
        assert!(find_device("same-id", vec![android(), phone(Platform::Ohos, "device")]).is_err());
        assert!(find_device("same-id", vec![phone(Platform::Android, "offline")]).is_err());
        Ok(())
    }
}
