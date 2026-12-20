use super::Platform;
use anyhow::Result;
use std::{fs, io::Write, path::Path};
const HOSTS: &[(&str, &str)] = include!(concat!(env!("OUT_DIR"), "/hosts.rs"));

/// Starting version for new apps and plugins, independent of SDK releases.
pub const DEFAULT_PROJECT_VERSION: &str = "0.1.0";

/// Only called on a newly created project. Builds never rewrite these sources.
pub fn scaffold(dir: &Path, name: &str, version: &str, selected: &[Platform]) -> Result<()> {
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
            let path = dir.join(file);
            fs::create_dir_all(path.parent().unwrap())?;
            let data = render(template, name, version);
            fs::File::create_new(&path)?.write_all(data.as_bytes())?;
        }
    }
    Ok(())
}

fn render(template: &str, name: &str, version: &str) -> String {
    template
        .replace("__IDENT__", &name.replace('-', "_"))
        .replace("__NAME__", name)
        .replace("__VERSION__", version)
        .replace("__MP_WECHAT_MIN__", maui_platform_mp_wechat::MIN_VERSION)
        .replace("__BUNDLE_NAME__", &name.replace('_', "-"))
}

pub(super) fn default_file(
    platform: Platform,
    name: &str,
    version: &str,
    file: &str,
) -> Result<String> {
    let relative = format!("{}/{file}", platform.name());
    let template = HOSTS
        .iter()
        .find(|(path, _)| *path == relative)
        .ok_or_else(|| anyhow::anyhow!("missing MAUI template {relative}"))?;
    Ok(render(template.1, name, version))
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
