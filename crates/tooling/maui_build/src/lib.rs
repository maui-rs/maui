//! Cargo build support for MAUI applications. Resolution happens on the host.
mod apple;
mod browser;
mod build;
mod desktop;
mod host;
pub use host::kotlin_package;
mod icons;
mod mobile;
mod mp_wechat;
mod ohos;
mod permissions;
mod providers;
mod scaffold;
mod settings;
pub use settings::generate_app;
mod tools;
mod web;
use anyhow::{Context, Result, bail, ensure};
pub use browser::Browser;
pub use build::{Artifact, Build, Format, application_platforms};
use clap::ValueEnum;
pub use mp_wechat::mp_wechat_ci;
pub use scaffold::{DEFAULT_PROJECT_VERSION, Organization, scaffold};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};
pub use tools::{Device, devices, doctor, emulators, logs};
pub use web::BaseHref;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, clap::ValueEnum, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Platform {
    Macos,
    Windows,
    Linux,
    Freebsd,
    Ios,
    Tvos,
    Watchos,
    Android,
    Ohos,
    Web,
    MpWechat,
}

impl Platform {
    /// Rust target used by a signed Apple device build.
    pub fn apple_device_target(self) -> Option<&'static str> {
        match self {
            Self::Ios => Some("aarch64-apple-ios"),
            Self::Tvos => Some("aarch64-apple-tvos"),
            Self::Watchos => Some("aarch64-apple-watchos"),
            _ => None,
        }
    }

    fn minimum_env(self) -> &'static str {
        match self {
            Platform::Tvos => "TVOS_DEPLOYMENT_TARGET",
            Platform::Watchos => "WATCHOS_DEPLOYMENT_TARGET",
            Platform::Ios => "IPHONEOS_DEPLOYMENT_TARGET",
            Platform::Macos => "MACOSX_DEPLOYMENT_TARGET",
            Platform::Android => "ANDROID_API_LEVEL",
            Platform::Ohos => "OHOS_API_LEVEL",
            Platform::Freebsd
            | Platform::Windows
            | Platform::Linux
            | Platform::Web
            | Platform::MpWechat => "MAUI_MIN_VERSION",
        }
    }

    /// Desktop targets own the initial bounds of the application window.
    pub fn is_desktop(self) -> bool {
        match self {
            Self::Macos | Self::Windows | Self::Linux | Self::Freebsd => true,
            Self::Ios
            | Self::Tvos
            | Self::Watchos
            | Self::Android
            | Self::Ohos
            | Self::Web
            | Self::MpWechat => false,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Macos => "macos",
            Self::Windows => "windows",
            Self::Linux => "linux",
            Self::Freebsd => "freebsd",
            Self::Ios => "ios",
            Self::Tvos => "tvos",
            Self::Watchos => "watchos",
            Self::Android => "android",
            Self::Ohos => "ohos",
            Self::Web => "web",
            Self::MpWechat => "mp-wechat",
        }
    }

    pub fn minimum(self) -> Option<&'static str> {
        match self {
            Self::Macos => Some("12.0"),
            Self::Windows => Some("10"),
            Self::Ios | Self::Tvos => Some("15.0"),
            Self::Watchos => Some("26.0"),
            Self::Android => Some("21"),
            Self::Ohos => Some(ohos::REGULAR),
            Self::MpWechat => Some(maui_platform_mp_wechat::MIN_VERSION),
            Self::Linux | Self::Freebsd | Self::Web => None,
        }
    }

    pub fn condition(self) -> Option<&'static str> {
        Some(self.dependency_condition())
    }

    /// Rust registration and host export use the same target constraint.
    pub fn dependency_condition(self) -> &'static str {
        match self {
            Self::Macos => r#"target_os = "macos""#,
            Self::Windows => r#"target_os = "windows""#,
            Self::Linux => r#"all(target_os = "linux", not(target_env = "ohos"))"#,
            Self::Freebsd => r#"target_os = "freebsd""#,
            Self::Ios => r#"target_os = "ios""#,
            Self::Tvos => r#"target_os = "tvos""#,
            Self::Watchos => r#"target_os = "watchos""#,
            Self::Android => r#"target_os = "android""#,
            Self::Ohos => r#"target_env = "ohos""#,
            Self::Web => r#"all(target_arch = "wasm32",target_os = "unknown")"#,
            Self::MpWechat => {
                r#"all(target_arch = "wasm32", target_os = "wasi", target_env = "p1")"#
            }
        }
    }

    /// A target may increase its minimum to satisfy installed plugins.
    fn minimum_for(self, wearable: bool) -> Option<&'static str> {
        if wearable && self == Self::Ohos {
            Some(ohos::WEARABLE)
        } else {
            self.minimum()
        }
    }

    pub fn validate_minimum(self, value: &str) -> Result<()> {
        self.validate_for(value, false)
    }

    fn validate_for(self, value: &str, wearable: bool) -> Result<()> {
        ensure!(!wearable || self == Self::Ohos, "--wearable requires ohos");
        if self == Self::Ohos {
            ensure!(
                value.parse::<u32>().is_ok(),
                "expected an integer HarmonyOS API level"
            );
        }
        let parsed = version(value)?;
        if let Some(min) = self.minimum_for(wearable) {
            ensure!(
                parsed >= version(min)?,
                "{} requires at least {min}",
                self.name()
            );
        }
        Ok(())
    }

    fn target(self) -> &'static str {
        match self {
            Self::Macos => "aarch64-apple-darwin",
            Self::Windows => "x86_64-pc-windows-msvc",
            Self::Linux => "x86_64-unknown-linux-gnu",
            Self::Freebsd => "x86_64-unknown-freebsd",
            Self::Ios => {
                cfg_select! {target_arch = "x86_64" => "x86_64-apple-ios", _ => "aarch64-apple-ios-sim"}
            }
            Self::Tvos => "aarch64-apple-tvos-sim",
            Self::Watchos => "aarch64-apple-watchos-sim",
            Self::Android => "aarch64-linux-android",
            Self::Ohos => "aarch64-unknown-linux-ohos",
            Self::Web => "wasm32-unknown-unknown",
            Self::MpWechat => maui_platform_mp_wechat::WASM_TARGET,
        }
    }

    fn parse(name: &str) -> Result<Self> {
        Self::from_str(name, false).map_err(|_| anyhow::anyhow!("unknown MAUI platform: {name}"))
    }

    // A federated implementation can put its adapter next to its own Cargo.toml.
    fn adapter(self, dir: &Path, provider: bool) -> Option<(&'static str, &'static str)> {
        let (backend, entry) = match self {
            Self::Android => ("kotlin", "platforms/android/PlatformPlugin.kt"),
            Self::Ohos => ("arkts", "platforms/ohos/PlatformPlugin.ets"),
            Self::MpWechat => ("typescript", "platforms/mp-wechat/index.ts"),
            _ => return None,
        };
        if provider
            && let Some((_, local)) = entry.rsplit_once('/')
            && dir.join(local).is_file()
        {
            return Some((backend, local));
        }
        Some((backend, entry))
    }

    fn is_apple(self) -> bool {
        matches!(self, Self::Macos | Self::Ios | Self::Tvos | Self::Watchos)
    }

    // Cargo metadata (JSON) and project manifests (TOML) use the same platform IDs.
    fn parse_list<'a>(names: impl Iterator<Item = Option<&'a str>>) -> Result<BTreeSet<Self>> {
        let mut selected = BTreeSet::new();
        for name in names {
            let name = name.context("expected a platform name")?;
            ensure!(
                selected.insert(Self::parse(name)?),
                "duplicate platform {name}"
            );
        }
        ensure!(!selected.is_empty(), "platforms must not be empty");
        Ok(selected)
    }

    fn current(os: &str, env: &str, arch: &str) -> Result<Self> {
        match (os, env, arch) {
            ("linux", "ohos", _) => Ok(Self::Ohos),
            ("unknown", _, "wasm32") => Ok(Self::Web),
            ("wasi", "p1", "wasm32") => Ok(Self::MpWechat),
            (os, _, _) => Self::parse(os),
        }
    }
}

// Platform versions are numeric components, never floating-point numbers.
fn version(s: &str) -> Result<[u32; 4]> {
    let mut parts = [0; 4];
    for (i, part) in s.split('.').enumerate() {
        ensure!(
            i < 4 && !part.is_empty() && part.bytes().all(|c| c.is_ascii_digit()),
            "invalid platform version {s:?}"
        );
        parts[i] = part.parse()?;
    }
    Ok(parts)
}

struct Plugin {
    id: String,
    providers: BTreeMap<Platform, PathBuf>,
    overridden: bool,
    name: String,
    alias: String,
    interface: String,
    manifest: PathBuf,
    platforms: BTreeMap<String, Value>,
    dependency: Dependency,
    conditional_runtime: bool,
}

enum Dependency {
    Unconditional,
    TargetSpecific,
    Disabled,
}

/// Check declarations from Cargo metadata, including local workspace members
/// before publishing. The Rust compiler checks the registration function itself.
#[doc(hidden)]
pub fn validate_plugin_package(package: &Value) -> Result<()> {
    Plugin::parse(package, "self").map(|_| ())
}

fn validate_service(package: &Value) -> Result<()> {
    let name = package["name"].as_str().context("missing plugin name")?;
    let runtime = package["dependencies"].as_array().is_some_and(|deps| {
        deps.iter()
            .any(|d| d["kind"].is_null() && d["name"] == "maui_plugin" && d["optional"] != true)
    });
    let library = package["targets"].as_array().is_some_and(|targets| {
        targets.iter().any(|t| {
            t["crate_types"]
                .as_array()
                .is_some_and(|types| types.iter().any(|k| k == "lib" || k == "rlib"))
                && t["src_path"]
                    .as_str()
                    .is_some_and(|src| Path::new(src).is_file())
        })
    });
    ensure!(
        runtime && library,
        "{name} must depend directly on maui_plugin and export register(&mut maui_plugin::Services) from a Rust library. Add the Rust service to src/lib.rs and keep native code in platforms/."
    );
    Ok(())
}

impl Plugin {
    fn declarations(
        plugin: &Value,
        targets: BTreeSet<Platform>,
    ) -> Result<BTreeMap<String, Value>> {
        let fields = plugin
            .as_object()
            .context("plugin metadata must be a table")?;
        let platforms: BTreeMap<_, _> = targets
            .into_iter()
            .map(|platform| {
                let name = platform.name();
                let options = fields.get(name).cloned().unwrap_or_else(|| json!({}));
                (name.to_owned(), options)
            })
            .collect();
        for key in fields.keys() {
            ensure!(
                matches!(key.as_str(), "implements" | "api-package") || platforms.contains_key(key),
                "unknown or undeclared MAUI plugin field {key}"
            );
        }
        Ok(platforms)
    }

    fn parse(package: &Value, alias: &str) -> Result<Option<Self>> {
        let maui = &package["metadata"]["maui"];
        let targets = maui
            .get("platforms")
            .map(|names| {
                let names = names.as_array().context("platforms must be a list")?;
                Platform::parse_list(names.iter().map(Value::as_str))
            })
            .transpose()?;
        let Some(plugin) = maui.get("plugin") else {
            return Ok(None);
        };
        validate_service(package)?;
        let name = package["name"].as_str().context("missing package name")?;
        let interface = match plugin.get("implements") {
            Some(v) => v
                .as_str()
                .filter(|s| {
                    !s.is_empty()
                        && s.bytes()
                            .all(|c| c.is_ascii_alphanumeric() || b"_-.".contains(&c))
                })
                .context("invalid plugin implements key")?,
            None => name,
        };
        let manifest = Path::new(package["manifest_path"].as_str().context("missing path")?);
        let dir = manifest.parent().context("missing parent")?;
        let provider = plugin.get("implements").is_some();
        let targets =
            targets.unwrap_or_else(|| Platform::value_variants().iter().copied().collect());
        let mut platforms = Self::declarations(plugin, targets)?;
        for (platform, options) in &mut platforms {
            let target = Platform::parse(platform)?;
            let fields = options
                .as_object_mut()
                .context("platform settings must be a table")?;
            if let Some(dependency) = fields.get("default-package") {
                ensure!(
                    fields.len() == 1 && dependency.as_str().is_some_and(|s| !s.is_empty()),
                    "default-package must name a dependency and own all {platform} settings"
                );
                continue;
            }
            let adapter = target.adapter(dir, provider);
            let has_entry = fields.contains_key("entry");
            let backend = fields
                .entry("backend")
                .or_insert_with(|| {
                    let default = match adapter {
                        Some((kind, path))
                            if target == Platform::MpWechat
                                || has_entry
                                || dir.join(path).is_file() =>
                        {
                            kind
                        }
                        _ if target.is_apple()
                            && (dir
                                .join("platforms")
                                .join(platform)
                                .join("Package.swift")
                                .is_file()
                                || dir.join("platforms/apple/Package.swift").is_file()
                                || (provider && dir.join("Package.swift").is_file())) =>
                        {
                            "swiftpm"
                        }
                        _ => "rust",
                    };
                    json!(default)
                })
                .as_str()
                .context("backend must be a string")?;
            let entry = adapter
                .filter(|(kind, _)| *kind == backend)
                .map(|(_, path)| path);
            ensure!(
                entry.is_some()
                    || backend == "rust"
                    || (target.is_apple() && backend == "swiftpm")
                    || (target == Platform::Ohos && backend == "ndk"),
                "unknown {platform} backend: {backend}"
            );
            let kotlin = backend == "kotlin";
            let arkts = backend == "arkts";
            for (key, value) in fields.iter() {
                if arkts && matches!(key.as_str(), "view" | "detach") {
                    ensure!(value.is_boolean(), "{key} must be a boolean");
                    continue;
                }
                if kotlin && key == "dependencies" {
                    for item in value
                        .as_array()
                        .context("expected a list of Maven coordinates")?
                    {
                        host::validate_coordinate(
                            item.as_str().context("expected a Maven coordinate")?,
                        )?;
                    }
                    continue;
                }
                if matches!(key.as_str(), "permissions" | "entitlements") {
                    permissions::validate(target, key, value)?;
                    continue;
                }
                ensure!(
                    (target == Platform::Ohos && key == "devices")
                        || key == "min-version"
                        || key == "backend"
                        || (entry.is_some() && key == "entry"),
                    "unknown {platform} field {key}"
                );
            }
            if kotlin {
                let org = package["metadata"]["maui"]
                    .get("org")
                    .map(|v| {
                        v.as_str()
                            .context("org must be a string")?
                            .parse::<Organization>()
                    })
                    .transpose()?
                    .unwrap_or_default();
                fields.insert("namespace".into(), json!(org.android_plugin_package(name)));
            }
            if target == Platform::Ohos {
                ohos::normalize(fields)?;
            } else if let Some(min) = target.minimum() {
                fields.entry("min-version").or_insert_with(|| json!(min));
            }
            if let Some(min) = fields.get_mut("min-version") {
                let declared = version(min.as_str().context("min-version must be a string")?)?;
                // An adapter may work on older clients. The page hosting it
                // also needs the MAUI runtime, including during inspection.
                if target == Platform::MpWechat
                    && declared < version(maui_platform_mp_wechat::MIN_VERSION)?
                {
                    *min = json!(maui_platform_mp_wechat::MIN_VERSION);
                }
            }
            if let Some(default) = entry {
                let entry = fields
                    .entry("entry")
                    .or_insert_with(|| json!(default))
                    .as_str()
                    .context("entry must be a path")?;
                ensure!(
                    !entry.is_empty()
                        && Path::new(entry)
                            .components()
                            .all(|c| matches!(c, std::path::Component::Normal(_))),
                    "invalid host entry"
                );
                let path = dir.join(entry);
                ensure!(
                    path.is_file() && path.canonicalize()?.starts_with(dir.canonicalize()?),
                    "missing or external host entry {entry}"
                );
            }
        }
        Ok(Some(Self {
            id: package["id"].as_str().context("missing package id")?.into(),
            providers: BTreeMap::new(),
            overridden: false,
            name: name.into(),
            alias: alias.into(),
            interface: interface.into(),
            manifest: manifest.to_owned(),
            platforms,
            dependency: Dependency::Unconditional,
            conditional_runtime: !package["dependencies"].as_array().is_some_and(|deps| {
                deps.iter().any(|d| {
                    d["name"] == "maui_plugin" && d["kind"].is_null() && d["target"].is_null()
                })
            }),
        }))
    }

    fn status(&self, platform: Platform, minimum: Option<&str>) -> Result<Support<'_>> {
        let Some(config) = self.platforms.get(platform.name()) else {
            return Ok(Support::Unsupported);
        };
        if matches!(self.dependency, Dependency::Disabled) || config["enabled"] == false {
            return Ok(Support::Disabled);
        }
        if self.overridden {
            return Ok(Support::Overridden);
        }
        if let (Some(required), Some(min)) = (config["min-version"].as_str(), minimum)
            && version(required)? > version(min)?
        {
            return Ok(Support::Requires(required));
        }
        Ok(Support::Supported)
    }
}

enum Support<'a> {
    Supported,
    Unsupported,
    Excluded,
    Disabled,
    Overridden,
    Requires(&'a str),
}

impl std::fmt::Display for Support<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Supported => f.write_str("supported"),
            Self::Unsupported => f.write_str("unsupported"),
            Self::Excluded => f.write_str("excluded"),
            Self::Disabled => f.write_str("disabled"),
            Self::Overridden => f.write_str("overridden"),
            Self::Requires(min) => write!(f, "requires {min}"),
        }
    }
}

enum Mode<'a> {
    Inspect(&'a [String]),
    Check(&'a [String]),
    Package(&'a Build),
    AllFeatures,
    Build,
}

#[expect(
    clippy::disallowed_methods,
    reason = "Cargo metadata runs only at build time or in the CLI"
)]
fn read_metadata(cmd: &mut Command) -> Result<Value> {
    let output = cmd.output().context("could not run cargo metadata")?;
    ensure!(
        output.status.success(),
        "cargo metadata failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(serde_json::from_slice(&output.stdout)?)
}

fn enabled_features() -> Result<Vec<String>> {
    // In build.rs Cargo normalizes feature names to uppercase and maps '-' to '_'.
    // Recover the spelling from Cargo, including implicit optional dependencies.
    if !env::vars_os().any(|(key, _)| key.as_encoded_bytes().starts_with(b"CARGO_FEATURE_")) {
        return Ok(Vec::new());
    }
    let graph = read_metadata(
        Command::new(env::var_os("CARGO").unwrap_or_else(|| "cargo".into())).args([
            "metadata",
            "--format-version=1",
            "--locked",
            "--offline",
            "--no-deps",
        ]),
    )?;
    let manifest =
        PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").context("missing CARGO_MANIFEST_DIR")?)
            .join("Cargo.toml");
    let package = graph["packages"]
        .as_array()
        .context("missing local packages")?
        .iter()
        .find(|p| {
            p["manifest_path"]
                .as_str()
                .is_some_and(|s| Path::new(s) == manifest)
        })
        .context("manifest missing from workspace")?;
    let features = package["features"]
        .as_object()
        .context("missing features")?;
    Ok(features
        .keys()
        .filter(|f| {
            let key = format!("CARGO_FEATURE_{}", f.to_ascii_uppercase().replace('-', "_"));
            env::var_os(key).is_some()
        })
        .cloned()
        .collect())
}

struct Discovery {
    plugins: Vec<Plugin>,
    override_targets: BTreeSet<Platform>,
    multiple_sdks: bool,
}

fn discover(target: Option<(&str, Platform)>, mode: Mode<'_>, wearable: bool) -> Result<Discovery> {
    let mut cmd = Command::new(env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
    cmd.args(["metadata", "--format-version=1"]);
    if let Some((target, _)) = target {
        cmd.args(["--filter-platform", target]);
    }
    match mode {
        Mode::AllFeatures => {
            cmd.arg("--all-features");
        }
        Mode::Build => {
            cmd.args(["--locked", "--offline", "--no-default-features"]);
            let features = enabled_features()?;
            if !features.is_empty() {
                cmd.arg("--features").arg(features.join(","));
            }
        }
        Mode::Package(options) => options.configure_cargo(&mut cmd),
        Mode::Inspect(features) | Mode::Check(features) => {
            if !features.is_empty() {
                cmd.arg("--features").arg(features.join(","));
            }
        }
    }
    let graph = read_metadata(&mut cmd)?;
    if matches!(mode, Mode::Build) {
        if let Some(path) = graph["workspace_root"].as_str() {
            for file in ["Cargo.lock", "Cargo.toml"] {
                println!(
                    "cargo:rerun-if-changed={}",
                    Path::new(path).join(file).display()
                );
            }
        }
    }
    let root = graph["resolve"]["root"]
        .as_str()
        .context("run in an application or plugin package, not a virtual workspace")?;
    let resolved = providers::Graph::new(&graph)?;
    let packages = &resolved.packages;
    let root_package = packages.get(root).context("unknown root package")?;
    let overrides = &root_package["metadata"]["maui"]["overrides"];
    let mut override_targets = BTreeSet::new();
    if !overrides.is_null() {
        for (key, entries) in overrides
            .as_object()
            .context("overrides must be a platform table")?
        {
            override_targets.insert(Platform::parse(key)?);
            ensure!(
                entries.is_object(),
                "expected overrides for {key} to be a table"
            );
        }
    }
    let mut defaults = BTreeSet::new();
    let mut result = Vec::new();
    if !matches!(mode, Mode::Build)
        && let Some(p) = Plugin::parse(root_package, "self")?
    {
        defaults.extend(
            p.platforms
                .values()
                .filter_map(|v| v["default-package"].as_str().map(str::to_owned)),
        );
        result.push(p)
    }
    // Breadth first, so a direct dependency always wins over a re-export.
    let mut seen = BTreeSet::new();
    for (alias, package, conditional) in resolved.plugin_edges(root)? {
        if !seen.insert(package["id"].as_str().context("missing plugin id")?) {
            continue;
        }
        if package["name"]
            .as_str()
            .is_some_and(|name| defaults.contains(name))
        {
            continue;
        }
        if let Some(mut plugin) = Plugin::parse(package, &alias)
            .with_context(|| format!("invalid MAUI metadata for {alias}"))?
        {
            if conditional {
                plugin.dependency = Dependency::TargetSpecific;
            }
            result.push(plugin);
        } else if matches!(mode, Mode::Build) && package["source"].is_null() {
            // Cargo.lock does not change when a path dependency edits export-plugins.
            let manifest = package["manifest_path"]
                .as_str()
                .context("missing manifest")?;
            println!("cargo:rerun-if-changed={manifest}");
        }
    }
    for plugin in &mut result {
        resolved.resolve(plugin, target.map(|(_, p)| p))?;
    }
    if let Some((_, platform)) = target {
        let devices = if platform == Platform::Ohos {
            let root = Path::new(
                root_package["manifest_path"]
                    .as_str()
                    .context("missing manifest")?,
            )
            .parent()
            .context("missing project directory")?;
            Some(ohos::devices(root, wearable, matches!(mode, Mode::Build))?)
        } else {
            None
        };
        resolved.select(&mut result, platform, overrides, devices.as_deref())?;
        resolved.check_sdks(root, &result, platform, &mode)?;
    }
    // Cargo omits disabled optional dependencies even in an unfiltered graph.
    // Only read a second graph for the catalog. Never use these extra entries
    // for code generation, host export, or the app's actual build.
    if target.is_none()
        && matches!(mode, Mode::Inspect(_))
        && root_package["dependencies"].as_array().is_some_and(|deps| {
            deps.iter()
                .any(|d| d["kind"].is_null() && d["optional"] == true)
        })
    {
        for mut extra in discover(None, Mode::AllFeatures, false)?.plugins {
            if !result.iter().any(|p| p.id == extra.id) {
                extra.dependency = Dependency::Disabled;
                result.push(extra);
            }
        }
    }
    result.sort_by(|a, b| a.alias.cmp(&b.alias));
    Ok(Discovery {
        plugins: result,
        override_targets,
        multiple_sdks: packages
            .values()
            .filter(|p| p["name"] == "maui_plugin")
            .nth(1)
            .is_some(),
    })
}

// Only Cargo knows which target-specific dependencies survive resolution.
// Never feed the unfiltered catalog to the registrant or a host exporter.
fn inspect_target(platform: Platform, mode: Mode<'_>, wearable: bool) -> Result<Vec<Plugin>> {
    let host = Platform::current(env::consts::OS, "", env::consts::ARCH)?;
    let target = if platform == host {
        env!("MAUI_CLI_HOST")
    } else {
        platform.target()
    };
    Ok(discover(Some((target, platform)), mode, wearable)?.plugins)
}

/// Check requirements without invoking a platform SDK.
pub fn check_platform(platform: Platform, features: &[String], wearable: bool) -> Result<()> {
    let project = build::Project::open(platform, None, wearable)?;
    project.check_host()?;
    let plugins = inspect_target(platform, Mode::Check(features), wearable)?;
    permissions::check(
        &plugins,
        platform,
        Some(&project.min),
        &project.host(),
        false,
    )?;
    if matches!(
        platform,
        Platform::Android | Platform::Ohos | Platform::MpWechat
    ) {
        let temp = tempfile::tempdir()?;
        let dir = temp.path().join("plugins");
        host::write(&plugins, platform, Some(&project.min), &dir, true)?;
    }
    Ok(())
}

/// Show direct and explicitly re-exported plugins, including disabled dependencies.
pub fn list_plugins(
    platform: Option<Platform>,
    minimum: Option<&str>,
    wearable: bool,
    json_output: bool,
    export: Option<&Path>,
    features: &[String],
) -> Result<()> {
    ensure!(
        !wearable || platform == Some(Platform::Ohos),
        "--wearable requires --platform ohos"
    );
    let matrix = platform.is_none();
    let platform = platform.unwrap_or(Platform::current(env::consts::OS, "", env::consts::ARCH)?);
    let configured = (platform == Platform::Ohos)
        .then(|| env::var(platform.minimum_env()).ok())
        .flatten();
    let minimum = minimum
        .or(configured.as_deref())
        .or(platform.minimum_for(wearable));
    if let Some(min) = minimum {
        version(min)?;
    }
    let Discovery {
        plugins,
        override_targets,
        multiple_sdks,
    } = discover(None, Mode::Inspect(features), false)?;
    let targets = if matrix {
        Platform::value_variants()
    } else {
        std::slice::from_ref(&platform)
    };
    let mut rows = Vec::new();
    let mut table = vec![vec!["plugin".to_string()]];
    for p in targets {
        table[0].push(p.name().to_owned());
    }
    let mut active = BTreeMap::new();
    // The complete graph is enough to report unambiguous declarations. Ask
    // Cargo again only when target filtering can change the selection, or when
    // the caller requested the exact graph for a single target or export.
    for &p in targets {
        let mut interfaces = BTreeSet::new();
        let conditional = plugins.iter().any(|plugin| {
            plugin.platforms.contains_key(p.name())
                && !matches!(plugin.dependency, Dependency::Disabled)
                && (plugin.conditional_runtime
                    || matches!(plugin.dependency, Dependency::TargetSpecific)
                    || !interfaces.insert(&plugin.interface))
        });
        if !matrix
            || (p == Platform::Ohos
                && plugins
                    .iter()
                    .any(|plugin| plugin.platforms.contains_key("ohos")))
            || conditional
            || multiple_sdks
            || override_targets.contains(&p)
            || (export.is_some() && platform == p)
        {
            active.insert(p, inspect_target(p, Mode::Inspect(features), wearable)?);
        }
    }
    if let Some(dir) = export {
        host::export(
            active.get(&platform).map_or(&[], Vec::as_slice),
            platform,
            minimum,
            dir,
        )?;
    }
    for plugin in &plugins {
        let mut cells = vec![format!("{} ({})", plugin.name, plugin.alias)];
        let mut statuses = BTreeMap::new();
        let mut implementations = BTreeMap::new();
        for &p in targets {
            let version = if p == platform { minimum } else { p.minimum() };
            let status = match plugin.status(p, version)? {
                status @ (Support::Disabled | Support::Unsupported) => status,
                status if !active.contains_key(&p) => status,
                _ => match active
                    .get(&p)
                    .and_then(|list| list.iter().find(|other| other.id == plugin.id))
                {
                    Some(other) => other.status(p, version)?,
                    None => Support::Excluded,
                },
            };
            if matches!(status, Support::Supported | Support::Requires(_)) {
                let selected = plugin.platforms[p.name()]["default-package"]
                    .as_str()
                    .unwrap_or(&plugin.name);
                implementations.insert(p.name(), selected);
            }
            cells.push(status.to_string());
            statuses.insert(p.name(), status.to_string());
        }
        let status = &statuses[platform.name()];
        let resolved = active
            .get(&platform)
            .and_then(|list| list.iter().find(|other| other.id == plugin.id));
        if json_output {
            let mut platforms = plugin.platforms.clone();
            if let Some(config) = resolved.and_then(|p| p.platforms.get("ohos")) {
                platforms.insert("ohos".into(), config.clone());
            }
            rows.push(json!({
                "name":plugin.name, "dependency":plugin.alias, "implements":plugin.interface,
                "platforms":platforms, "implementations":implementations, "target":platform.name(), "status":status, "matrix":statuses
            }));
        } else if matrix {
            table.push(cells);
        } else {
            let provider = implementations
                .get(platform.name())
                .filter(|&&name| name != plugin.name)
                .map(|name| format!(" via {name}"))
                .unwrap_or_default();
            let devices = resolved
                .and_then(|p| p.platforms.get(platform.name()))
                .and_then(|c| c["active-devices"].as_array())
                .map(|list| {
                    format!(
                        " ({})",
                        list.iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                })
                .unwrap_or_default();
            println!(
                "{} ({})  {}: {}{provider}{devices}  [{}]",
                plugin.name,
                plugin.alias,
                platform.name(),
                status,
                plugin
                    .platforms
                    .keys()
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
    }
    if json_output {
        println!("{}", serde_json::to_string_pretty(&rows)?);
    } else if plugins.is_empty() {
        println!("No direct MAUI plugins.");
    } else if matrix {
        let widths = (0..table[0].len())
            .map(|i| table.iter().map(|r| r[i].len()).max().unwrap_or(0))
            .collect::<Vec<_>>();
        for row in table {
            let line = row
                .iter()
                .zip(&widths)
                .map(|(cell, width)| format!("{cell:width$}"))
                .collect::<Vec<_>>()
                .join("  ");
            println!("{}", line.trim_end());
        }
    }
    Ok(())
}

/// Call from the app's build.rs. Source is written only to Cargo's OUT_DIR.
pub fn generate_plugins() -> Result<()> {
    let target = env::var("TARGET")?;
    let platform = Platform::current(
        &env::var("CARGO_CFG_TARGET_OS")?,
        &env::var("CARGO_CFG_TARGET_ENV")?,
        &env::var("CARGO_CFG_TARGET_ARCH")?,
    )?;
    println!("cargo:rerun-if-env-changed=MAUI_BUILD_HOST");
    if platform == Platform::Ohos && env::var("MAUI_BUILD_HOST").as_deref() == Ok("ohos") {
        mobile::link_ohos()?;
    }
    let key = platform.minimum_env();
    println!("cargo:rerun-if-env-changed={key}");
    println!("cargo:rerun-if-changed=Cargo.toml");
    let wearable = platform == Platform::Ohos && {
        println!("cargo:rerun-if-env-changed=MAUI_OHOS_WEARABLE");
        env::var("MAUI_OHOS_WEARABLE").as_deref() == Ok("1")
    };
    let provided = env::var(key).ok();
    if let Some(value) = &provided {
        platform.validate_for(value, wearable)?;
    }
    let minimum = provided.as_deref().or(platform.minimum_for(wearable));
    let mut registrations = String::new();

    let plugins = discover(Some((&target, platform)), Mode::Build, wearable)?.plugins;
    let root =
        PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").context("missing application directory")?);
    permissions::check(
        &plugins,
        platform,
        minimum,
        &build::host_path(&root, platform),
        true,
    )?;
    for plugin in plugins {
        println!("cargo:rerun-if-changed={}", plugin.manifest.display());
        for manifest in plugin.providers.values() {
            println!("cargo:rerun-if-changed={}", manifest.display());
        }
        match plugin.status(platform, minimum)? {
            Support::Overridden | Support::Disabled => continue,
            Support::Unsupported | Support::Excluded => {
                println!(
                    "cargo:warning={} does not support {}, skipping registration",
                    plugin.name,
                    platform.name()
                );
                continue;
            }
            Support::Requires(min) => {
                bail!("{} on {} requires {min}", plugin.name, platform.name())
            }
            Support::Supported => {}
        }
        let alias = &plugin.alias;
        ensure!(
            alias.split("::").all(|part| !part.is_empty()
                && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')),
            "invalid Rust crate alias"
        );
        let path = alias
            .split("::")
            .map(|part| format!("r#{part}"))
            .collect::<Vec<_>>()
            .join("::");
        let registration = format!(
            "services.register_plugin({:?}, ::{path}::register)?;",
            plugin.interface
        );
        if let Some(condition) = ohos::guard(&plugin) {
            registrations.push_str(&format!("    if {condition} {{ {registration} }}\n"));
        } else {
            registrations.push_str(&format!("    {registration}\n"));
        }
    }
    let code = format!(
        "pub fn maui_register_plugins(services: &mut ::maui::plugin::Services) -> Result<(), ::maui::plugin::RegistrationError> {{\n    let _ = &services;\n{registrations}    Ok(())\n}}\n"
    );
    let code = if platform == Platform::MpWechat {
        code
    } else {
        code + "pub fn maui_services() -> Result<::maui::plugin::Services, ::maui::plugin::RegistrationError> {\n    let mut services = ::maui::plugin::Services::default();\n    maui_register_plugins(&mut services)?;\n    Ok(services)\n}\n"
    };
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").context("missing OUT_DIR")?).join("maui_plugins.rs"),
        code,
    )?;
    Ok(())
}
