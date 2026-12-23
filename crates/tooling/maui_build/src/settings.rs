//! One source of app defaults for packaging and for Cargo's build script.
use crate::Platform;
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::{
    env, fs,
    path::{Path, PathBuf},
};

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct Window {
    title: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
    min_width: Option<u32>,
    min_height: Option<u32>,
    resizable: Option<bool>,
}

#[derive(Default)]
pub(super) struct Identity {
    pub org: crate::Organization,
    pub display_name: Option<String>,
    pub identifier: Option<AppIdentifier>,
}

pub(super) struct AppIdentifier(String);

impl AppIdentifier {
    pub(super) fn as_str(&self) -> &str {
        &self.0
    }

    fn parse(value: &toml::Value, target: Platform) -> Result<Self> {
        let id = value.as_str().context("identifier must be a string")?;
        let allowed = |label: &str| match target {
            Platform::Android | Platform::Ohos => {
                label
                    .as_bytes()
                    .first()
                    .is_some_and(u8::is_ascii_alphabetic)
                    && label
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'_')
            }
            Platform::Ios
            | Platform::Tvos
            | Platform::Watchos
            | Platform::Macos
            | Platform::Windows => {
                !label.is_empty()
                    && label
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            }
            Platform::Linux | Platform::Freebsd | Platform::Web | Platform::MpWechat => false,
        };
        ensure!(
            id.contains('.') && id.split('.').all(allowed),
            "invalid identifier {id:?} for {}",
            target.name()
        );
        Ok(Self(id.to_owned()))
    }
}

fn has_identifier(platform: Platform) -> bool {
    matches!(
        platform,
        Platform::Android
            | Platform::Ohos
            | Platform::Macos
            | Platform::Ios
            | Platform::Tvos
            | Platform::Watchos
            | Platform::Windows
    )
}

pub(super) struct Settings {
    pub icon: Option<PathBuf>,
    pub identity: Identity,
    window: Window,
}

impl Settings {
    pub(super) fn parse(manifest: &toml::Table, platform: Platform, root: &Path) -> Result<Self> {
        let maui = manifest
            .get("package")
            .and_then(|v| v.get("metadata"))
            .and_then(|v| v.get("maui"));
        let Some(settings) = maui else {
            return Ok(Self {
                icon: None,
                identity: Identity::default(),
                window: Window::default(),
            });
        };
        let mut values = settings
            .get("window")
            .map(|v| v.as_table().cloned().context("expected a window table"))
            .transpose()?
            .unwrap_or_default();
        let mut icon = settings.get("icon");
        let mut display_name = settings.get("name");
        let mut identifier = settings.get("identifier");
        if let Some(overrides) = settings.get("target") {
            for (name, options) in overrides
                .as_table()
                .context("expected platform overrides")?
            {
                let target = Platform::parse(name)?;
                let table = options.as_table().context("expected platform settings")?;
                for key in table.keys() {
                    ensure!(
                        key == "icon"
                            || key == "name"
                            || (key == "identifier" && has_identifier(target))
                            || (key == "window" && target.is_desktop()),
                        "unsupported {name} setting {key}"
                    );
                }
                if platform == target {
                    icon = options.get("icon").or(icon);
                    display_name = options.get("name").or(display_name);
                    identifier = options.get("identifier").or(identifier);
                    if let Some(window) = options.get("window") {
                        values.extend(
                            window
                                .as_table()
                                .context("expected a window table")?
                                .clone(),
                        );
                    }
                }
            }
        }
        let display_name = display_name
            .map(|v| -> Result<String> {
                let name = v.as_str().context("application name must be a string")?;
                ensure!(
                    !name.trim().is_empty() && !name.chars().any(char::is_control),
                    "invalid application name"
                );
                Ok(name.to_owned())
            })
            .transpose()?;
        let identifier = identifier
            .filter(|_| has_identifier(platform))
            .map(|v| AppIdentifier::parse(v, platform))
            .transpose()?;
        let identity = Identity {
            org: settings
                .get("org")
                .map(|v| {
                    v.as_str()
                        .context("org must be a string")?
                        .parse::<crate::Organization>()
                })
                .transpose()?
                .unwrap_or_default(),
            display_name,
            identifier,
        };
        let mut window: Window = toml::Value::Table(values)
            .try_into()
            .context("invalid package.metadata.maui.window")?;
        if window.title.is_none() {
            window.title = identity.display_name.clone();
        }
        for (name, value) in [
            ("width", window.width),
            ("height", window.height),
            ("min-width", window.min_width),
            ("min-height", window.min_height),
        ] {
            if let Some(size) = value {
                ensure!(
                    (1..=65535).contains(&size),
                    "window.{name} must be in 1..=65535"
                );
            }
        }
        ensure!(
            window.min_width.is_some() == window.min_height.is_some(),
            "set window.min-width and window.min-height together"
        );
        ensure!(
            window.min_width.unwrap_or(0) <= window.width.unwrap_or(500)
                && window.min_height.unwrap_or(0) <= window.height.unwrap_or(500),
            "minimum window size exceeds initial size"
        );
        let icon = if platform == Platform::MpWechat {
            None
        } else {
            icon.map(|value| -> Result<PathBuf> {
                let path = root.join(value.as_str().context("icon must be a PNG path")?);
                let file = path
                    .canonicalize()
                    .with_context(|| format!("missing MAUI icon {}", path.display()))?;
                ensure!(
                    file.starts_with(root.canonicalize()?) && file.is_file(),
                    "icon must be a file in the application directory"
                );
                Ok(file)
            })
            .transpose()?
        };
        Ok(Self {
            window,
            icon,
            identity,
        })
    }

    fn window_code(&self, platform: Platform) -> String {
        if !platform.is_desktop() {
            return "fn maui_window_options(_: &::maui::App) -> ::maui::WindowOptions { Default::default() }\n".into();
        }
        let w = &self.window;
        let (width, height) = (w.width.unwrap_or(500), w.height.unwrap_or(500));
        let min = match (w.min_width, w.min_height) {
            (Some(x), Some(y)) => format!("Some(size(px({x}.0),px({y}.0)))"),
            _ => "None".into(),
        };
        let title = w
            .title
            .as_ref()
            .map_or_else(|| "None".to_owned(), |s| format!("Some({s:?}.into())"));
        let resizable = w.resizable.unwrap_or(true);
        format!(
            r#"fn maui_window_options(cx: &::maui::App) -> ::maui::WindowOptions {{
    use ::maui::{{px, size, TitlebarOptions, WindowBounds, WindowOptions}};
    WindowOptions {{
        window_bounds: Some(WindowBounds::centered(None, size(px({width}.0),px({height}.0)),cx)),
        window_min_size: {min},
        is_resizable: {resizable},
        titlebar: Some(TitlebarOptions {{ title: {title}, ..Default::default() }}),
        ..Default::default()
    }}
}}
"#
        )
    }
}

fn asset_code(manifest: &toml::Table, root: &Path) -> Result<String> {
    let mut code = String::from("maui::EmbeddedAssets(&[\n");
    if let Some(items) = manifest
        .get("package")
        .and_then(|p| p.get("metadata"))
        .and_then(|m| m.get("maui"))
        .and_then(|m| m.get("assets"))
    {
        let mut names = std::collections::BTreeSet::new();
        for entry in items
            .as_array()
            .context("maui.assets must be an array of file paths")?
        {
            let name = entry.as_str().context("expected an asset path")?;
            ensure!(
                !name.contains(['\\', ':', '\r', '\n'])
                    && name
                        .split('/')
                        .all(|s| !s.is_empty() && s != "." && s != ".."),
                "expected a package-relative asset path, got {name:?}"
            );
            let path = root.join(name);
            ensure!(
                path.is_file() && path.canonicalize()?.starts_with(root.canonicalize()?),
                "invalid or missing asset {name:?}"
            );
            ensure!(names.insert(name), "duplicate asset {name:?}");
        }
        for name in names {
            println!("cargo:rerun-if-changed={name}");
            code.push_str(&format!(
                "({name:?},include_bytes!(concat!(env!(\"CARGO_MANIFEST_DIR\"),\"/\",{name:?}))),\n"
            ));
        }
    }
    code.push_str("])");
    Ok(code)
}

/// Generate the application window defaults, executable resources and plugin registrar.
pub fn generate_app() -> Result<()> {
    let root =
        PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").context("missing manifest directory")?);
    let out = PathBuf::from(env::var_os("OUT_DIR").context("missing OUT_DIR")?);
    let manifest = fs::read_to_string(root.join("Cargo.toml"))?.parse::<toml::Table>()?;
    let platform = Platform::current(
        &env::var("CARGO_CFG_TARGET_OS")?,
        &env::var("CARGO_CFG_TARGET_ENV")?,
        &env::var("CARGO_CFG_TARGET_ARCH")?,
    )?;
    let settings = Settings::parse(&manifest, platform, &root)?;
    fs::write(out.join("maui_assets.rs"), asset_code(&manifest, &root)?)?;
    fs::write(out.join("maui_window.rs"), settings.window_code(platform))?;
    if let Some(icon) = settings.icon
        && platform == Platform::Windows
    {
        println!("cargo:rerun-if-changed={}", icon.display());
        super::icons::windows_exe(&icon, &out)?;
    }
    crate::generate_plugins()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn assets_require_explicit_package_files() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        for (name, valid) in [
            ("Cargo.toml", true),
            ("../Cargo.toml", false),
            ("src", false),
            ("/missing", false),
        ] {
            let manifest = format!("package.metadata.maui.assets = [{name:?}]")
                .parse()
                .unwrap();
            assert_eq!(asset_code(&manifest, root).is_ok(), valid);
        }
    }

    #[test]
    fn shared_and_target_settings_are_merged_before_codegen() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for name in ["desktop.png", "other.png"] {
            fs::write(root.join(name), []).unwrap();
        }
        let manifest = r#"[package.metadata.maui]
icon="desktop.png"
[package.metadata.maui.window]
title="Hello \"MAUI\""
width=900
height=600
resizable=false
[package.metadata.maui.target.windows]
icon="other.png"
[package.metadata.maui.target.windows.window]
width=1000
"#
        .parse()
        .unwrap();
        let settings = Settings::parse(&manifest, Platform::Windows, root).unwrap();
        assert!(settings.icon.as_ref().unwrap().ends_with("other.png"));
        let code = settings.window_code(Platform::Windows);
        assert!(code.contains("px(1000.0),px(600.0)"));
        assert!(code.contains("is_resizable: false"));
        assert!(code.contains(r#"Hello \"MAUI\""#));
        let settings = Settings::parse(&manifest, Platform::Linux, root).unwrap();
        assert!(settings.icon.unwrap().ends_with("desktop.png"));
        assert_eq!(settings.window.width, Some(900));
        let mobile = Settings::parse(&manifest, Platform::Ios, root).unwrap();
        assert!(!mobile.window_code(Platform::Ios).contains("WindowBounds"));
    }
}
