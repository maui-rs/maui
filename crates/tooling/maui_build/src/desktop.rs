use super::{
    Build, Format, Platform,
    build::{Project, publish, run},
};
use anyhow::{Context, Result, ensure};
use std::{env, fs, path::PathBuf, process::Command};

pub(super) fn build(b: &Build, p: &Project) -> Result<PathBuf> {
    ensure!(
        p.platform.name() == env::consts::OS,
        "{} packaging requires a native host",
        p.platform.name()
    );
    let exe = b.artifact(p, None, &mut b.cargo("build"))?;
    if matches!(p.format, Format::Bin | Format::Exe) {
        return Ok(exe);
    }
    let dir = tempfile::tempdir_in(&p.out)?;
    let out = p.out.join(p.platform.name());
    let name = &p.name;
    match p.platform {
        Platform::Macos => {
            let app = dir.path().join(format!("{name}.app"));
            let contents = app.join("Contents");
            fs::create_dir_all(contents.join("MacOS"))?;
            fs::copy(exe, contents.join("MacOS").join(name))?;
            super::apple::write_info(p, &contents)?;
            if let Some(icon) = p.app_icon()? {
                icon.macos(&contents)?;
            }
            let sign = env::var("MAUI_MACOS_SIGN_IDENTITY").unwrap_or_else(|_| "-".into());
            let mut signer = Command::new("codesign");
            signer.args(["--force", "--sign", &sign]);
            let entitlements = p.host().join("Entitlements.plist");
            if entitlements.try_exists()? {
                signer.arg("--entitlements").arg(entitlements);
            }
            run(signer.arg(&app))?;
            if p.format == Format::Dmg {
                let dmg = p.out.join(format!("{name}.dmg"));
                run(Command::new("hdiutil")
                    .args(["create", "-ov", "-format", "UDZO", "-srcfolder"])
                    .arg(&app)
                    .arg(&dmg))?;
                return Ok(dmg);
            }
            Ok(publish(dir, &out)?.join(format!("{name}.app")))
        }
        Platform::Windows => {
            if p.host().try_exists()? {
                super::build::copy_tree(&p.host(), dir.path(), super::build::HostFiles::Msix)?;
            }
            if let Some(icon) = p.app_icon()? {
                icon.msix(dir.path())?;
            }
            fs::copy(exe, dir.path().join(format!("{name}.exe")))?;
            let arch = match env::consts::ARCH {
                "x86_64" => "x64",
                "x86" => "x86",
                "aarch64" => "arm64",
                _ => anyhow::bail!("unsupported MSIX architecture"),
            };
            let manifest = dir.path().join("AppxManifest.xml");
            fs::write(
                &manifest,
                msix_manifest(
                    p.host_file("AppxManifest.xml")?.replace("__ARCH__", arch),
                    &p.identity,
                )?,
            )?;
            let msix = p.out.join(format!("{name}.msix"));
            run(Command::new("makeappx")
                .args(["pack", "/o", "/d"])
                .arg(dir.path())
                .arg("/p")
                .arg(&msix))?;
            if let Ok(id) = env::var("MAUI_WINDOWS_CERT_SHA1") {
                run(Command::new("signtool")
                    .args(["sign", "/fd", "SHA256", "/sha1", &id])
                    .arg(&msix))?;
            } else {
                eprintln!("Unsigned MSIX. Configure MAUI_WINDOWS_CERT_SHA1 for distribution.")
            }
            Ok(msix)
        }
        Platform::Linux | Platform::Freebsd => {
            let format = match p.format {
                Format::Deb => "deb",
                Format::Rpm => "rpm",
                Format::Pkg => "freebsd",
                _ => unreachable!(),
            };
            let output = p.out.join(format!(
                "{name}.{}",
                if format == "freebsd" { "pkg" } else { format }
            ));
            let dest = if p.platform == Platform::Freebsd {
                "usr/local/bin"
            } else {
                "usr/bin"
            };
            let bin = dir.path().join(dest);
            fs::create_dir_all(&bin)?;
            fs::copy(exe, bin.join(name))?;
            let applications = dir.path().join(if p.platform == Platform::Freebsd {
                "usr/local/share/applications"
            } else {
                "usr/share/applications"
            });
            fs::create_dir_all(&applications)?;
            if let Some(icon) = p.app_icon()? {
                icon.unix(
                    applications.parent().context("missing share directory")?,
                    name,
                )?;
            }
            let mut entry = p.host_file("app.desktop")?;
            if let Some(label) = &p.identity.display_name {
                let mut main = false;
                let mut output = String::new();
                for line in entry.lines() {
                    if line.starts_with('[') {
                        main = line.trim() == "[Desktop Entry]";
                    }
                    if main && line.starts_with("Name=") {
                        output.push_str("Name=");
                        output.push_str(&label.replace('\\', "\\\\"));
                    } else {
                        output.push_str(line);
                    }
                    output.push('\n');
                }
                entry = output;
            }
            fs::write(applications.join(format!("{name}.desktop")), entry)?;
            run(Command::new("fpm")
                .args([
                    "-s",
                    "dir",
                    "-t",
                    format,
                    "-f",
                    "-n",
                    &name.replace('_', "-").to_ascii_lowercase(),
                    "-v",
                    &p.version,
                    "-C",
                ])
                .arg(dir.path())
                .arg("-p")
                .arg(&output)
                .arg("."))?;
            Ok(output)
        }
        _ => unreachable!(),
    }
}

// Replace only the selected XML values. Keep resource paths, publisher,
// executable name, namespaces and additional application capabilities intact.
fn msix_manifest(mut xml: String, identity: &super::settings::Identity) -> Result<String> {
    let doc = roxmltree::Document::parse(&xml).context("invalid AppxManifest.xml")?;
    let mut edits = Vec::new();
    for node in doc.descendants().filter(|n| n.is_element()) {
        match node.tag_name().name() {
            "Identity" if node.parent_element() == Some(doc.root_element()) => {
                if let Some(id) = &identity.identifier {
                    let attr = node
                        .attribute_node("Name")
                        .context("missing MSIX identity Name")?;
                    edits.push((attr.range_value(), id.as_str().to_owned()));
                }
            }
            "DisplayName"
                if node
                    .parent_element()
                    .is_some_and(|n| n.tag_name().name() == "Properties") =>
            {
                if let Some(name) = &identity.display_name {
                    let text = node
                        .first_child()
                        .filter(|n| n.is_text())
                        .context("missing MSIX DisplayName")?;
                    edits.push((text.range(), super::build::escape_markup(name)));
                }
            }
            "VisualElements" => {
                if let Some(name) = &identity.display_name
                    && let Some(attr) = node.attribute_node("DisplayName")
                {
                    edits.push((attr.range_value(), super::build::escape_markup(name)));
                }
            }
            _ => {}
        }
    }
    for (range, value) in edits.into_iter().rev() {
        xml.replace_range(range, &value);
    }
    Ok(xml)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;

    #[test]
    fn msix_updates_only_identity_and_display_names() -> Result<()> {
        let metadata = r#"[package.metadata.maui]
name = "Notes & Photos"
identifier = "org.example.notes"
[package.metadata.maui.target.windows]
identifier = "org.example.windows"
"#
        .parse::<toml::Table>()?;
        let settings = Settings::parse(&metadata, Platform::Windows, std::path::Path::new("."))?;
        let xml = super::super::scaffold::default_file(
            Platform::Windows,
            "notes",
            "0.9.1",
            &settings.identity.org,
            "AppxManifest.xml",
        )?;
        let xml = msix_manifest(xml, &settings.identity)?;
        let doc = roxmltree::Document::parse(&xml)?;
        let element = |name| {
            doc.descendants()
                .find(|n| n.tag_name().name() == name)
                .unwrap()
        };
        assert_eq!(
            element("Identity").attribute("Name"),
            Some("org.example.windows")
        );
        assert_eq!(element("Identity").attribute("Publisher"), Some("CN=MAUI"));
        assert_eq!(element("DisplayName").text(), Some("Notes & Photos"));
        assert_eq!(
            element("VisualElements").attribute("DisplayName"),
            Some("Notes & Photos")
        );
        assert_eq!(
            element("Application").attribute("Executable"),
            Some("notes.exe")
        );
        Ok(())
    }
}
