use super::{
    Build, Format,
    build::{Project, capture, run},
    tools::configured,
};
use anyhow::{Context, Result, ensure};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

pub(super) fn bundle_id(app: &Path) -> Result<String> {
    Ok(String::from_utf8(capture(
        Command::new("plutil")
            .args(["-extract", "CFBundleIdentifier", "raw", "-o", "-"])
            .arg(app.join("Info.plist")),
    )?)?
    .trim()
    .into())
}

pub(super) fn write_info(p: &Project, bundle: &Path) -> Result<()> {
    let path = bundle.join("Info.plist");
    let info = p
        .host_file("Info.plist")?
        .replace("__MINIMUM_OS__", &p.min)
        .replace("__BUNDLE_NAME__", &p.name.replace('_', "-"))
        .replace("__NAME__", &p.name);
    fs::write(&path, info)?;
    run(Command::new("plutil").args(["-lint", "-s"]).arg(&path))?;
    let set = |key: &str, value: &str| {
        run(Command::new("plutil")
            .args(["-replace", key, "-string", value])
            .arg(&path))
    };
    if let Some(name) = &p.identity.display_name {
        set("CFBundleName", name)?;
        set("CFBundleDisplayName", name)?;
    }
    if let Some(id) = &p.identity.identifier {
        set("CFBundleIdentifier", id.as_str())?;
    }
    Ok(())
}

pub(super) fn sdk_name(platform: super::Platform, device: bool) -> Result<&'static str> {
    Ok(match (platform, device) {
        (super::Platform::Ios, true) => "iphoneos",
        (super::Platform::Ios, false) => "iphonesimulator",
        (super::Platform::Tvos, true) => "appletvos",
        (super::Platform::Tvos, false) => "appletvsimulator",
        (super::Platform::Watchos, true) => "watchos",
        (super::Platform::Watchos, false) => "watchsimulator",
        _ => anyhow::bail!("unsupported Apple target"),
    })
}

pub(super) fn package(b: &Build, p: &Project) -> Result<PathBuf> {
    let device = p.format == Format::Ipa;
    let prefix = format!("MAUI_{}", p.platform.name().to_ascii_uppercase());
    let sdk = sdk_name(p.platform, device)?;
    let identity = if device {
        env::var(format!("{prefix}_SIGN_IDENTITY"))
            .with_context(|| format!("set {prefix}_SIGN_IDENTITY"))?
    } else {
        "-".into()
    };
    let binary = b.artifact(
        p,
        p.rust_target(),
        b.cargo("build").env(p.platform.minimum_env(), &p.min),
    )?;
    let temp = tempfile::tempdir_in(&p.out)?;
    let app = format!("{}.app", p.name);
    let payload = temp.path().join("Payload");
    let bundle = payload.join(&app);
    fs::create_dir_all(&bundle)?;
    write_info(p, &bundle)?;
    if let Some(icon) = p.app_icon()? {
        icon.apple(temp.path(), &bundle, sdk, &p.min)?;
    }
    fs::copy(&binary, bundle.join(&p.name))?;
    let mut sign = Command::new("codesign");
    sign.args(["--force", "--sign", &identity]);
    if device {
        let profile = configured(&format!("{prefix}_PROFILE"))
            .with_context(|| format!("set {prefix}_PROFILE to a matching provisioning profile"))?;
        let embedded = bundle.join("embedded.mobileprovision");
        fs::copy(profile, &embedded)?;
        let decoded = temp.path().join("profile.plist");
        run(Command::new("security")
            .args(["cms", "-D", "-i"])
            .arg(embedded)
            .arg("-o")
            .arg(&decoded))?;
        let team = String::from_utf8(capture(
            Command::new("plutil")
                .args([
                    "-extract",
                    "ApplicationIdentifierPrefix.0",
                    "raw",
                    "-o",
                    "-",
                ])
                .arg(&decoded),
        )?)?;
        let id = bundle_id(&bundle)?;
        let expected = format!("{}.{}", team.trim(), id);
        let provided = String::from_utf8(capture(
            Command::new("plutil")
                .args([
                    "-extract",
                    "Entitlements.application-identifier",
                    "raw",
                    "-o",
                    "-",
                ])
                .arg(&decoded),
        )?)?;
        let actual = provided.trim();
        ensure!(
            expected == actual
                || actual
                    .strip_suffix('*')
                    .is_some_and(|v| expected.starts_with(v)),
            "provisioning profile does not cover {id}"
        );
        let entitlements = temp.path().join("signed.plist");
        let custom = p.host().join("Entitlements.plist");
        if custom.exists() {
            fs::copy(custom, &entitlements)?;
        } else {
            fs::write(&entitlements, "<plist version=\"1.0\"><dict/></plist>")?;
        }
        run(Command::new("plutil")
            .args(["-replace", "application-identifier", "-string", &expected])
            .arg(&entitlements))?;
        let team_id = String::from_utf8(capture(
            Command::new("plutil")
                .args(["-extract", "TeamIdentifier.0", "raw", "-o", "-"])
                .arg(decoded),
        )?)?;
        run(Command::new("plutil")
            .args([
                "-replace",
                "com\\.apple\\.developer\\.team-identifier",
                "-string",
                team_id.trim(),
            ])
            .arg(&entitlements))?;
        sign.arg("--entitlements").arg(entitlements);
    }
    run(sign.arg(&bundle))?;
    run(Command::new("codesign")
        .args(["--verify", "--strict"])
        .arg(&bundle))?;
    if device {
        let out = p.out.join(p.platform.name());
        fs::create_dir_all(&out)?;
        let dest = out.join(format!("{}.ipa", p.name));
        run(Command::new("ditto")
            .args(["-c", "-k", "--keepParent", "--norsrc"])
            .arg(payload)
            .arg(&dest))?;
        Ok(dest)
    } else {
        let dest = binary.with_extension("app");
        if dest.exists() {
            ensure!(
                !dest.is_symlink() && dest.join("Info.plist").is_file(),
                "unmanaged simulator bundle"
            );
            fs::rename(&dest, temp.path().join("previous"))?;
        }
        fs::rename(bundle, &dest)?;
        Ok(dest)
    }
}
