use super::Platform;
use anyhow::{Result, ensure};
use std::{fs, io::Write, path::Path};
const HOSTS: &[(&str, &str)] = include!(concat!(env!("OUT_DIR"), "/hosts.rs"));

/// Starting version for new apps, UI packages and plugins, independent of SDK releases.
pub const DEFAULT_PROJECT_VERSION: &str = "0.1.0";

/// The reverse-domain prefix shared by generated native applications and plugins.
#[derive(Clone, Debug)]
pub struct Organization(String);

impl Default for Organization {
    fn default() -> Self {
        Self("rs.maui".into())
    }
}

impl std::fmt::Display for Organization {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::str::FromStr for Organization {
    type Err = anyhow::Error;

    fn from_str(value: &str) -> Result<Self> {
        // Use the intersection of the supported native identifier formats. The
        // same segments also become directory names in Android source trees.
        ensure!(
            value.contains('.')
                && value.split('.').all(|part| {
                    part.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
                        && part.bytes().all(|b| b.is_ascii_alphanumeric())
                }),
            "expected a reverse domain such as com.example, with at least two dot-separated alphanumeric segments starting with a letter"
        );
        Ok(Self(value.into()))
    }
}

impl Organization {
    /// Shared by the Kotlin template, its JNI entry point and the app registrant.
    pub fn android_plugin_package(&self, name: &str) -> String {
        format!("{}.plugins.{}", self.0, name.replace('-', "_"))
    }
}

fn mobile_id(org: &Organization, name: &str) -> String {
    let mut ident = name.replace('-', "_");
    if !ident
        .as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphabetic)
    {
        ident.insert_str(0, "app");
    }
    format!("{org}.{ident}")
}

/// Only called on a newly created project. Builds never rewrite these sources.
pub fn scaffold(
    dir: &Path,
    name: &str,
    version: &str,
    org: &Organization,
    selected: &[Platform],
) -> Result<()> {
    ensure!(
        !name.is_empty()
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'),
        "invalid project name"
    );
    let package_path = mobile_id(org, name).replace('.', "/");
    if selected.iter().any(|p| *p != Platform::MpWechat) {
        fs::create_dir(dir.join("assets"))?;
        icon(&dir.join("assets/icon.png"), 1024)?;
    }
    let dir = dir.join("platforms");
    fs::create_dir(&dir)?;
    for platform in selected {
        fs::create_dir(dir.join(platform.name()))?;
        for &(file, template) in HOSTS {
            if !file.starts_with(&format!("{}/", platform.name())) {
                continue;
            }
            let file = file.replace("__PACKAGE__", &package_path);
            let path = dir.join(file);
            fs::create_dir_all(path.parent().unwrap())?;
            let data = render(template, name, version, org);
            fs::File::create_new(&path)?.write_all(data.as_bytes())?;
        }
    }
    Ok(())
}

fn render(template: &str, name: &str, version: &str, org: &Organization) -> String {
    let mobile = mobile_id(org, name);
    template
        .replace("__MOBILE_ID__", &mobile)
        .replace("__KOTLIN_PACKAGE__", &super::kotlin_package(&mobile))
        .replace(
            "__BUNDLE_ID__",
            &format!("{org}.{}", name.replace('_', "-")),
        )
        .replace("__VERSION__", version)
        .replace("__MP_WECHAT_MIN__", maui_platform_mp_wechat::MIN_VERSION)
        .replace("__NAME__", name)
}

pub(super) fn default_file(
    platform: Platform,
    name: &str,
    version: &str,
    org: &Organization,
    file: &str,
) -> Result<String> {
    let relative = format!("{}/{file}", platform.name());
    let template = HOSTS
        .iter()
        .find(|(path, _)| *path == relative)
        .ok_or_else(|| anyhow::anyhow!("missing MAUI template {relative}"))?;
    Ok(render(template.1, name, version, org))
}

// A single editable source for all generated launcher icons.
fn icon(path: &Path, size: u32) -> Result<()> {
    let icon = image::RgbImage::from_fn(size, size, |column, row| {
        let x = (column as f32 / size as f32 - 0.5).abs();
        let y = row as f32 / size as f32;
        let mark = (0.26..0.74).contains(&y)
            && x < 0.32
            && (x > 0.20 || (y + 1.2 * x - 0.59).abs() < 0.09);
        image::Rgb(if mark { [255, 255, 255] } else { [22, 93, 232] })
    });
    let mut file = fs::File::create_new(path)?;
    icon.write_to(&mut file, image::ImageFormat::Png)?;
    Ok(())
}
