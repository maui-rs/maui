//! Locate tools from explicit overrides, SDK installations, and PATH.
use super::{
    Platform,
    build::{Project, capture, run},
};
use anyhow::{Context, Result, bail, ensure};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

pub(super) fn home() -> PathBuf {
    env::var_os("HOME")
        .or_else(|| env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_default()
}
pub(super) fn configured(key: &str) -> Option<PathBuf> {
    env::var_os(key)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}
pub(super) fn android() -> PathBuf {
    configured("ANDROID_HOME")
        .or_else(|| configured("ANDROID_SDK_ROOT"))
        .unwrap_or_else(|| {
            cfg_select! {
                target_os="macos"=>home().join("Library/Android/sdk"),
                target_os="windows"=>home().join("AppData/Local/Android/Sdk"),
                _=>home().join("Android/Sdk"),
            }
        })
}
pub(super) fn deveco() -> PathBuf {
    configured("DEVECO_HOME")
        .unwrap_or_else(|| PathBuf::from("/Applications/DevEco-Studio.app/Contents"))
}
pub(super) fn sdk() -> PathBuf {
    configured("DEVECO_SDK_HOME").unwrap_or_else(|| deveco().join("sdk"))
}
pub(super) fn ohos() -> PathBuf {
    configured("OHOS_NDK_HOME").unwrap_or_else(|| sdk().join("default/openharmony/native"))
}
pub(super) fn ndk() -> Result<PathBuf> {
    if let Some(path) = configured("ANDROID_NDK_HOME") {
        return Ok(path);
    }
    fs::read_dir(android().join("ndk"))
        .context("install an Android NDK or set ANDROID_NDK_HOME")?
        .flatten()
        .filter(|f| f.path().join("toolchains/llvm").is_dir())
        .max_by_key(|f| {
            f.file_name()
                .to_string_lossy()
                .split('.')
                .filter_map(|n| n.parse::<u32>().ok())
                .collect::<Vec<_>>()
        })
        .map(|e| e.path())
        .context("missing Android NDK")
}
pub(super) fn java() -> Option<PathBuf> {
    configured("MAUI_JAVA_HOME")
        .or_else(|| configured("JAVA_HOME").filter(|path| binary(path.join("bin/jlink")).is_some()))
        .or_else(|| {
            let path = PathBuf::from("/Applications/Android Studio.app/Contents/jbr/Contents/Home");
            path.is_dir().then_some(path)
        })
}
pub(super) fn binary(path: PathBuf) -> Option<PathBuf> {
    if path.is_file() {
        return Some(path);
    }
    if cfg!(windows) {
        for ext in ["exe", "cmd", "bat"] {
            let p = path.with_extension(ext);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}
pub(super) fn tool(name: &str) -> Result<PathBuf> {
    let mut paths = Vec::new();
    if let Some(path) = configured(&format!(
        "MAUI_{}",
        name.replace('-', "_").to_ascii_uppercase()
    )) {
        paths.push(path);
    }
    match name {
        "adb" => paths.push(android().join("platform-tools/adb")),
        "emulator" => paths.push(android().join("emulator/emulator")),
        "harmony-emulator" => paths.push(deveco().join("tools/emulator/Emulator")),
        "hdc" => paths.push(sdk().join("default/openharmony/toolchains/hdc")),
        "hvigorw" => paths.push(deveco().join("tools/hvigor/bin/hvigorw")),
        "ohpm" => paths.push(deveco().join("tools/ohpm/bin/ohpm")),
        "gradle" => {
            if let Some(path) = configured("GRADLE_HOME") {
                paths.push(path.join("bin/gradle"))
            }
            for dist in ["bin", "all"] {
                let cache = configured("GRADLE_USER_HOME")
                    .unwrap_or_else(|| home().join(".gradle"))
                    .join(format!("wrapper/dists/gradle-9.3.1-{dist}"));
                for entry in fs::read_dir(cache).into_iter().flatten().flatten() {
                    paths.push(entry.path().join("gradle-9.3.1/bin/gradle"))
                }
            }
        }
        "mp-wechat" => {
            cfg_select! {
                target_os="macos" => {
                    for root in [PathBuf::from("/Applications"), home().join("Applications")] {
                        paths.push(root.join("wechatwebdevtools.app/Contents/MacOS/cli"));
                    }
                }
                target_os="windows" => {
                    for root in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"]
                        .into_iter().filter_map(configured) {
                        for dir in ["微信web开发者工具", "微信开发者工具", "WeChat DevTools"] {
                            paths.push(root.join("Tencent").join(dir).join("cli.bat"));
                        }
                    }
                }
                _ => {}
            }
        }
        "java" => {
            if let Some(j) = java() {
                paths.push(j.join("bin/java"))
            }
        }
        "tsc" => paths.extend([
            PathBuf::from("platforms/mp-wechat/node_modules/.bin/tsc"),
            PathBuf::from("mp-wechat/node_modules/.bin/tsc"),
        ]),
        _ => {}
    }
    if let Some(path) = env::var_os("PATH") {
        paths.extend(env::split_paths(&path).map(|p| p.join(name)))
    }
    paths.into_iter().find_map(binary).context(format!(
        "missing {name}. Install it or set MAUI_{}",
        name.replace('-', "_").to_ascii_uppercase()
    ))
}
pub(super) fn harmony(name: &str) -> Result<Command> {
    let mut cmd = Command::new(tool(name)?);
    let tools = deveco().join("tools");
    let mut paths = vec![
        tools.join("node/bin"),
        tools.join("ohpm/bin"),
        tools.join("hvigor/bin"),
    ];
    paths.extend(env::split_paths(&env::var_os("PATH").unwrap_or_default()));
    cmd.env("PATH", env::join_paths(paths)?)
        .env("DEVECO_SDK_HOME", sdk());
    Ok(cmd)
}

/// Check the active compiler, including non-rustup toolchains. Only an
/// absent standard library needs rustup and potentially a network connection.
fn rust_target_installed(target: &str) -> Result<bool> {
    let compiler = configured("RUSTC").unwrap_or_else(|| "rustc".into());
    let path = String::from_utf8(capture(Command::new(compiler).args([
        "--print",
        "target-libdir",
        "--target",
        target,
    ]))?)?;
    let dir = Path::new(path.trim());
    if !dir.try_exists()? {
        return Ok(false);
    }
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let file = entry.file_name();
        let name = file.to_string_lossy();
        if name.starts_with("libstd-") && name.ends_with(".rlib") {
            return Ok(true);
        }
    }
    Ok(false)
}

pub(super) fn ensure_rust_target(target: &str) -> Result<()> {
    if rust_target_installed(target).with_context(|| format!("checking Rust target {target}"))? {
        return Ok(());
    }
    eprintln!("Installing Rust target {target} for the active toolchain");
    let rustup = tool("rustup").with_context(|| {
        format!(
            "Rust target {target} is missing. Install rustup to manage Rust targets automatically"
        )
    })?;
    run(Command::new(rustup).args(["target", "add", target])).with_context(|| {
        format!("could not install Rust target {target} for the active toolchain")
    })?;
    ensure!(
        rust_target_installed(target)?,
        "Rust target {target} is still missing. Check that RUSTC and rustup use the same toolchain"
    );
    Ok(())
}

pub fn doctor(platform: Option<Platform>) -> Result<()> {
    let can_install = tool("rustup").is_ok();
    let mut errors = 0;
    for p in <Platform as clap::ValueEnum>::value_variants()
        .iter()
        .copied()
        .filter(|p: &Platform| platform.is_none_or(|t| *p == t))
    {
        let names: &[&str] = match p {
            Platform::Android => &["java", "gradle", "adb"],
            Platform::Ohos => &["ohpm", "hvigorw", "hdc"],
            Platform::MpWechat => &["node", "npm"],
            Platform::Web => &["wasm-bindgen"],
            Platform::Ios | Platform::Macos => &["xcrun", "codesign"],
            Platform::Windows => &["link"],
            Platform::Linux | Platform::Freebsd => &["cc"],
        };
        println!("{}", p.name());
        let mut check = |name: &str, found: bool| {
            println!("  [{}] {name}", if found { "ok" } else { "missing" });
            if !found {
                errors += 1
            }
        };
        let rust = if p.name() == env::consts::OS {
            env!("MAUI_CLI_HOST")
        } else {
            p.target()
        };
        let mut check_target = |name: &str| -> Result<()> {
            let present = rust_target_installed(name)?;
            if !present
                && can_install
                && matches!(
                    p,
                    Platform::Android
                        | Platform::Ohos
                        | Platform::Web
                        | Platform::MpWechat
                        | Platform::Ios
                )
            {
                println!("  [auto] {name} will be installed on the first build that needs it");
            } else {
                check(name, present);
            }
            Ok(())
        };
        check_target(rust)?;
        if p == Platform::Ios {
            check_target("aarch64-apple-ios")?;
        }
        for name in names {
            check(name, tool(name).is_ok())
        }
        match p {
            Platform::Android => {
                check(
                    "JDK jlink",
                    java()
                        .and_then(|root| binary(root.join("bin/jlink")))
                        .or_else(|| tool("jlink").ok())
                        .is_some(),
                );
                check(
                    "Android SDK 36",
                    android().join("platforms/android-36/android.jar").is_file(),
                );
                check(
                    "Android NDK",
                    ndk().is_ok_and(|d| d.join("toolchains/llvm").is_dir()),
                );
            }
            Platform::Ohos => check("HarmonyOS NDK", ohos().join("llvm/bin").is_dir()),

            Platform::MpWechat => println!(
                "  Requires WeChat base library {}+. Optional developer tools: {}. CI needs miniprogram-ci and an upload key.",
                maui_platform_mp_wechat::MIN_VERSION,
                if tool("mp-wechat").is_ok() {
                    "installed"
                } else {
                    "unavailable"
                }
            ),
            Platform::Windows | Platform::Linux | Platform::Macos | Platform::Freebsd => {
                check("native build host", p.name() == env::consts::OS)
            }
            Platform::Web | Platform::Ios => {}
        }
    }
    ensure!(
        platform.is_none() || errors == 0,
        "{errors} missing requirements"
    );
    Ok(())
}

fn device(p: Platform, id: Option<&str>) -> Result<Command> {
    let (name, flag) = match p {
        Platform::Android => ("adb", "-s"),
        Platform::Ohos => ("hdc", "-t"),
        _ => bail!("expected android or ohos"),
    };
    let mut c = Command::new(tool(name)?);
    if let Some(id) = id {
        c.args([flag, id]);
    }
    Ok(c)
}

pub fn devices(selected: Option<Platform>, emulators: bool) -> Result<()> {
    for p in [Platform::Android, Platform::Ohos, Platform::Ios] {
        if selected.is_some_and(|s| s != p) {
            continue;
        }
        let (name, args): (&str, &[&str]) = match (p, emulators) {
            (Platform::Android, true) => ("emulator", &["-list-avds"]),
            (Platform::Android, false) => ("adb", &["devices", "-l"]),
            (Platform::Ohos, false) => ("hdc", &["list", "targets"]),
            (Platform::Ohos, true) => ("harmony-emulator", &["-list"]),
            (Platform::Ios, true) => ("xcrun", &["simctl", "list", "devices", "available"]),
            (Platform::Ios, false) => ("xcrun", &["xctrace", "list", "devices"]),
            _ => unreachable!(),
        };
        if selected.is_none() && tool(name).is_err() {
            continue;
        }
        println!("{}", p.name());
        run(Command::new(tool(name)?).args(args))?;
    }
    ensure!(
        selected.is_none_or(|s| matches!(s, Platform::Android | Platform::Ohos | Platform::Ios)),
        "choose android, ohos or ios"
    );
    Ok(())
}

pub fn logs(p: Platform, id: Option<&str>) -> Result<()> {
    match p {
        Platform::Android => run(device(p, id)?.arg("logcat")),
        Platform::Ohos => run(device(p, id)?.arg("shell").arg("hilog")),
        Platform::Ios => run(Command::new("xcrun").args([
            "simctl",
            "spawn",
            id.unwrap_or("booted"),
            "log",
            "stream",
        ])),
        _ => bail!("choose android, ohos or ios"),
    }
}

fn valid_component(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_'))
}

fn android_component(badging: &str) -> Result<String> {
    let field = |prefix: &str| {
        badging
            .lines()
            .find_map(|line| line.strip_prefix(prefix)?.split_once('\'').map(|(v, _)| v))
    };
    let package = field("package: name='").context("missing APK id")?;
    let activity = field("launchable-activity: name='")
        .context("APK has no launchable Activity with MAIN and LAUNCHER")?;
    ensure!(
        valid_component(package) && valid_component(activity),
        "invalid Android launcher"
    );
    Ok(format!("{package}/{activity}"))
}

pub(super) fn launch(p: &Project, artifact: &Path, id: Option<&str>, threads: bool) -> Result<()> {
    match p.platform {
        Platform::Android => {
            let apk = android().join("build-tools");
            let aapt = fs::read_dir(apk)?
                .flatten()
                .filter_map(|d| binary(d.path().join("aapt")))
                .max()
                .context("install Android Build Tools")?;
            let out = String::from_utf8(capture(
                Command::new(aapt).args(["dump", "badging"]).arg(artifact),
            )?)?;
            let component = android_component(&out)?;
            run(device(p.platform, id)?
                .args(["install", "-r"])
                .arg(artifact))?;
            run(device(p.platform, id)?.args([
                "shell",
                "am",
                "start",
                "-W",
                "-n",
                &component,
            ]))
        }
        Platform::Ohos => {
            if artifact.to_string_lossy().ends_with("-unsigned.hap") {
                eprintln!("Unsigned HAP. Physical devices need MAUI_OHOS_SIGNING_CONFIG.");
            }
            let config: serde_json::Value =
                json5::from_str(&fs::read_to_string(p.host().join("AppScope/app.json5"))?)?;
            let module = p.host().join("entry/src/main/module.json5");
            let manifest: serde_json::Value = json5::from_str(&fs::read_to_string(module)?)?;
            let ability = manifest["module"]["mainElement"]
                .as_str()
                .context("missing module.mainElement")?;
            let bundle = p.identity.identifier.as_ref()
                .map(|id| id.as_str())
                .or_else(|| config["app"]["bundleName"].as_str())
                .context("missing bundleName")?;
            ensure!(
                valid_component(bundle) && valid_component(ability),
                "invalid bundleName or mainElement"
            );
            hdc(device(p.platform, id)?
                .args(["install", "-r"])
                .arg(artifact))?;
            hdc(device(p.platform, id)?.args([
                "shell",
                "aa",
                "start",
                "-a",
                ability,
                "-b",
                bundle,
            ]))
        }
        Platform::Ios if p.format == super::Format::Ipa => {
            let id = id.context("missing physical device ID")?;
            let tmp = tempfile::tempdir_in(&p.out)?;
            run(Command::new("ditto")
                .args(["-x", "-k"])
                .arg(artifact)
                .arg(tmp.path()))?;
            let app = tmp.path().join("Payload").join(format!("{}.app", p.name));
            run(Command::new("xcrun")
                .args(["devicectl", "device", "install", "app", "--device", id])
                .arg(&app))?;
            run(Command::new("xcrun").args([
                "devicectl",
                "device",
                "process",
                "launch",
                "--device",
                id,
                &super::apple::bundle_id(&app)?,
            ]))
        }
        Platform::Ios => {
            let id = id.unwrap_or("booted");
            if id != "booted" {
                run(Command::new("xcrun").args(["simctl", "bootstatus", id, "-b"]))?;
            }
            run(Command::new("xcrun")
                .args(["simctl", "install", id])
                .arg(artifact))?;
            run(Command::new("xcrun").args([
                "simctl",
                "launch",
                id,
                &super::apple::bundle_id(artifact)?,
            ]))
        }
        Platform::MpWechat => run(Command::new(tool("mp-wechat")
            .with_context(|| format!("Install WeChat DevTools or import {} manually", artifact.display()))?)
            .args(["open", "--project"])
            .arg(artifact)).with_context(||format!(
                "WeChat DevTools could not open the project. Check its CLI service port and token, or import {} manually",artifact.display()
            )),
        Platform::Web => {
            println!("http://127.0.0.1:8080");
            let mut server = Command::new("python3");
            server.current_dir(artifact);
            if threads {
                server.args(["-c", include_str!("serve_threads.py")]);
            } else {
                server.args(["-m", "http.server", "8080", "--bind", "127.0.0.1"]);
            }
            run(&mut server)
        }
        Platform::Macos => run(Command::new("open").arg(artifact)),
        Platform::Windows | Platform::Linux | Platform::Freebsd => run(&mut Command::new(artifact)),
    }
}

// Some hdc versions return exit code zero even when the device rejected the command.
fn hdc(cmd: &mut Command) -> Result<()> {
    let text = String::from_utf8_lossy(&capture(cmd)?).into_owned();
    let lower = text.to_ascii_lowercase();
    ensure!(
        lower.contains("success") && !lower.contains("fail"),
        "HarmonyOS command failed: {text}"
    );
    print!("{text}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launcher_comes_from_the_packaged_manifest() -> Result<()> {
        let package = "package: name='org.example.demo' versionCode='2'\n";
        assert!(android_component(package).is_err());
        let manifest =
            format!("{package}launchable-activity: name='org.product.Launcher' label=''\n");
        assert_eq!(
            android_component(&manifest)?,
            "org.example.demo/org.product.Launcher"
        );
        Ok(())
    }
}
