//! Locate tools from explicit overrides, SDK installations, and PATH.
use super::{
    Platform,
    build::{Project, capture, run},
};
use anyhow::{Context, Result, bail, ensure};
use std::{
    env,
    ffi::OsString,
    fs,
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
    let root = configured("OHOS_SDK_NATIVE")
        .or_else(|| configured("OHOS_NDK_HOME"))
        .unwrap_or_else(|| sdk().join("default/openharmony/native"));
    if root.join("native/llvm").is_dir() {
        root.join("native")
    } else {
        root
    }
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
        .filter(|p: &Platform| match platform {
            Some(selected) => *p == selected,
            None if p.is_desktop() => p.name() == env::consts::OS,
            None if p.apple_device_target().is_some() => cfg!(target_os = "macos"),
            None => true,
        })
    {
        let names: &[&str] = match p {
            Platform::Android => &["java", "gradle", "adb"],
            Platform::Ohos => &["ohpm", "hvigorw", "hdc"],
            Platform::MpWechat => &["node", "npm"],
            Platform::Web => &["cargo"],
            Platform::Ios | Platform::Tvos | Platform::Watchos | Platform::Macos => {
                &["xcrun", "codesign"]
            }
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
                        | Platform::Tvos
                        | Platform::Watchos
                )
            {
                println!("  [auto] {name} will be installed on the first build that needs it");
            } else {
                check(name, present);
            }
            Ok(())
        };
        check_target(rust)?;
        if let Some(target) = p.apple_device_target() {
            check_target(target)?;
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
            Platform::Ios | Platform::Tvos | Platform::Watchos => {
                for device in [false, true] {
                    let sdk = super::apple::sdk_name(p, device)?;
                    check(
                        sdk,
                        tool("xcrun").is_ok_and(|tool| {
                            capture(Command::new(tool).args(["--sdk", sdk, "--show-sdk-path"]))
                                .is_ok()
                        }),
                    );
                }
                if tool("xcrun").is_ok() {
                    let runtime = list_apple(true)
                        .and_then(|list| select_simulator(p, None, p.minimum().unwrap(), &list));
                    if let Err(error) = runtime {
                        println!("  [simulator] {error}");
                    }
                }
            }
            Platform::Web => {
                for browser in super::browser::devices() {
                    println!("  [browser] {} (maui run -d {})", browser.name, browser.id);
                }
                if let Some(path) = configured("MAUI_WASM_BINDGEN") {
                    check("MAUI_WASM_BINDGEN", binary(path).is_some());
                } else {
                    println!(
                        "  [auto] MAUI selects or installs the matching wasm-bindgen-cli at build time"
                    );
                }
            }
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

#[derive(Debug, Eq, PartialEq)]
struct AppleDevice {
    name: String,
    id: String,
    state: String,
    version: String,
}

fn apple_devices(
    platform: Platform,
    sim: bool,
    list: &serde_json::Value,
) -> Result<Vec<AppleDevice>> {
    let mut found = Vec::new();
    if sim {
        for (runtime, devices) in list["devices"]
            .as_object()
            .context("invalid simctl device list")?
        {
            let Some((os, version)) = runtime.rsplit('.').next().and_then(|s| s.split_once('-'))
            else {
                continue;
            };
            if !os.eq_ignore_ascii_case(platform.name()) {
                continue;
            }
            let version = version.replace('-', ".");
            for device in devices.as_array().context("invalid simctl runtime")? {
                if device["isAvailable"] == false {
                    continue;
                }
                found.push(AppleDevice {
                    name: device["name"].as_str().context("simulator name")?.into(),
                    id: device["udid"].as_str().context("simulator UDID")?.into(),
                    state: device["state"].as_str().unwrap_or_default().into(),
                    version: version.clone(),
                });
            }
        }
    } else {
        for device in list["result"]["devices"]
            .as_array()
            .context("invalid devicectl device list")?
        {
            let hardware = &device["hardwareProperties"];
            if !hardware["platform"]
                .as_str()
                .is_some_and(|os| os.eq_ignore_ascii_case(platform.name()))
            {
                continue;
            }
            let props = &device["deviceProperties"];
            found.push(AppleDevice {
                name: props["name"].as_str().unwrap_or("Apple device").into(),
                id: device["identifier"].as_str().context("device ID")?.into(),
                state: device["connectionProperties"]["tunnelState"]
                    .as_str()
                    .unwrap_or_default()
                    .into(),
                version: props["osVersionNumber"].as_str().unwrap_or_default().into(),
            });
        }
    }
    Ok(found)
}

fn list_apple(sim: bool) -> Result<serde_json::Value> {
    if sim {
        Ok(serde_json::from_slice(&capture(
            Command::new(tool("xcrun")?).args(["simctl", "list", "devices", "available", "-j"]),
        )?)?)
    } else {
        let temp = tempfile::tempdir()?;
        let json = temp.path().join("devices.json");
        capture(
            Command::new(tool("xcrun")?)
                .args(["devicectl", "list", "devices", "--json-output"])
                .arg(&json),
        )?;
        Ok(serde_json::from_slice(&fs::read(json)?)?)
    }
}

fn select_simulator(
    platform: Platform,
    id: Option<&str>,
    minimum: &str,
    list: &serde_json::Value,
) -> Result<AppleDevice> {
    let minimum = super::version(minimum)?;
    let mut devices = apple_devices(platform, true, list)?;
    devices.retain(|device| {
        let v = device
            .version
            .split('.')
            .take_while(|s| s.bytes().all(|c| c.is_ascii_digit()))
            .collect::<Vec<_>>()
            .join(".");
        super::version(&v).is_ok_and(|v| v >= minimum)
            && match id {
                Some("booted") => device.state == "Booted",
                Some(id) => device.id.eq_ignore_ascii_case(id) || device.name == id,
                None => true,
            }
    });
    if devices.len() > 1 && id.is_none() {
        if devices.iter().any(|s| s.state == "Booted") {
            devices.retain(|s| s.state == "Booted");
        } else {
            // A fresh Xcode runtime creates several models. Prefer the newest
            // installed OS and its first device when no simulator is running.
            devices.sort_by_key(|device| std::cmp::Reverse(super::version(&device.version).ok()));
            devices.truncate(1);
        }
    }
    ensure!(
        !devices.is_empty(),
        "no matching {} simulator. Check maui emulators {}",
        platform.name(),
        platform.name()
    );
    ensure!(
        devices.len() == 1,
        "multiple {} simulators match. Use -d with a simulator UDID",
        platform.name()
    );
    Ok(devices.remove(0))
}

/// Use the same IDs for listings and for an unqualified `maui run -d ID`.
#[derive(Debug, serde::Serialize)]
pub struct Device {
    pub platform: Platform,
    pub id: String,
    pub name: String,
    pub state: String,
    pub simulator: bool,
}

fn connected(platform: Platform, output: &str) -> Vec<Device> {
    output
        .lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let id = parts.next()?;
            let state = match platform {
                Platform::Android => {
                    let status = parts.next()?;
                    if !matches!(
                        status,
                        "device" | "offline" | "unauthorized" | "recovery" | "bootloader"
                    ) {
                        return None;
                    }
                    status
                }
                Platform::Ohos if !id.starts_with('[') && parts.next().is_none() => "device",
                _ => return None,
            };
            let name = parts
                .find_map(|s| s.strip_prefix("model:"))
                .unwrap_or(platform.name())
                .replace('_', " ");
            Some(Device {
                platform,
                id: id.into(),
                name,
                state: state.into(),
                simulator: platform == Platform::Android && id.starts_with("emulator-"),
            })
        })
        .collect()
}

pub fn devices(selected: Option<Platform>) -> Result<Vec<Device>> {
    let mut devices = Vec::new();
    let want = |p| selected.is_none_or(|s| s == p);
    let desktop = Platform::parse(env::consts::OS)?;
    if let Some(platform) = selected.filter(|p| p.is_desktop()) {
        ensure!(
            platform == desktop,
            "{} requires a native host",
            platform.name()
        );
    }
    for (platform, name) in [
        (desktop, "Desktop"),
        (Platform::Web, "Web preview"),
        (Platform::MpWechat, "WeChat DevTools"),
    ] {
        if !want(platform) {
            continue;
        }
        if platform == Platform::MpWechat
            && let Err(err) = tool("mp-wechat")
        {
            if selected.is_some() {
                return Err(err);
            }
            continue;
        }
        devices.push(Device {
            platform,
            id: platform.name().into(),
            name: name.into(),
            state: "local".into(),
            simulator: false,
        });
        if platform == Platform::Web {
            devices.extend(super::browser::devices());
        }
    }
    // An unavailable optional SDK should not hide devices from other SDKs.
    for (platform, name, args) in [
        (Platform::Android, "adb", ["devices", "-l"]),
        (Platform::Ohos, "hdc", ["list", "targets"]),
    ] {
        if !want(platform) {
            continue;
        }
        let path = match tool(name) {
            Ok(path) => path,
            Err(_) if selected.is_none() => continue,
            Err(err) => return Err(err),
        };
        match capture(Command::new(path).args(args)) {
            Ok(list) => devices.extend(connected(platform, &String::from_utf8_lossy(&list))),
            Err(error) if selected.is_none() => eprintln!("{}: {error}", platform.name()),
            Err(error) => return Err(error),
        }
    }
    let apple = [Platform::Ios, Platform::Tvos, Platform::Watchos];
    if apple.iter().copied().any(want) && (selected.is_some() || tool("xcrun").is_ok()) {
        for simulator in [true, false] {
            let list = match list_apple(simulator) {
                Ok(list) => list,
                Err(error) if selected.is_none() || !devices.is_empty() => {
                    eprintln!("Apple device discovery: {error}");
                    continue;
                }
                Err(error) => return Err(error),
            };
            for platform in apple.into_iter().filter(|&p| want(p)) {
                for device in apple_devices(platform, simulator, &list)? {
                    if simulator && device.state != "Booted" {
                        continue;
                    }
                    devices.push(Device {
                        platform,
                        name: format!("{} {}", device.name, device.version).trim().into(),
                        id: device.id,
                        state: device.state,
                        simulator,
                    });
                }
            }
        }
    }
    Ok(devices)
}

pub fn emulators(selected: Option<Platform>) -> Result<()> {
    let mut apple_list = None;
    ensure!(
        selected.is_none_or(|p| p.apple_device_target().is_some()
            || matches!(p, Platform::Android | Platform::Ohos)),
        "choose android, ohos, ios, tvos or watchos"
    );
    for p in [
        Platform::Android,
        Platform::Ohos,
        Platform::Ios,
        Platform::Tvos,
        Platform::Watchos,
    ] {
        if selected.is_some_and(|s| s != p) {
            continue;
        }
        let (name, args): (&str, &[&str]) = match p {
            Platform::Android => ("emulator", &["-list-avds"]),
            Platform::Ohos => ("harmony-emulator", &["-list"]),
            Platform::Ios | Platform::Tvos | Platform::Watchos => {
                if selected.is_none() && tool("xcrun").is_err() {
                    continue;
                }
                if apple_list.is_none() {
                    apple_list = Some(list_apple(true)?);
                }
                println!("{}", p.name());
                for device in apple_devices(p, true, apple_list.as_ref().unwrap())? {
                    println!(
                        "  {} {} ({}) {}",
                        device.name, device.version, device.id, device.state
                    );
                }
                continue;
            }
            _ => unreachable!(),
        };
        if selected.is_none() && tool(name).is_err() {
            continue;
        }
        println!("{}", p.name());
        run(Command::new(tool(name)?).args(args))?;
    }
    Ok(())
}

pub fn logs(p: Platform, id: Option<&str>) -> Result<()> {
    match p {
        Platform::Android => run(device(p, id)?.arg("logcat")),
        Platform::Ohos => run(device(p, id)?.arg("shell").arg("hilog")),
        Platform::Ios | Platform::Tvos | Platform::Watchos => run(Command::new(tool("xcrun")?)
            .args([
                "simctl",
                "spawn",
                &select_simulator(
                    p,
                    id.or(Some("booted")),
                    p.minimum().unwrap(),
                    &list_apple(true)?,
                )?
                .id,
                "log",
                "stream",
            ])),
        _ => bail!("choose android, ohos, ios, tvos or watchos"),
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

pub(super) fn launch(
    p: &Project,
    artifact: &Path,
    id: Option<&str>,
    args: &[OsString],
) -> Result<()> {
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
            // Always run the installed build, even if an activity from a
            // previous run is still in the foreground.
            run(device(p.platform, id)?
                .args(["install", "-r"])
                .arg(artifact))?;
            run(device(p.platform, id)?.args([
                "shell",
                "am",
                "start",
                "-W",
                "-S",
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
        Platform::Ios | Platform::Tvos | Platform::Watchos if p.format == super::Format::Ipa => {
            let id = id.context("missing physical device ID")?;
            let tmp = tempfile::tempdir_in(&p.out)?;
            run(Command::new("ditto")
                .args(["-x", "-k"])
                .arg(artifact)
                .arg(tmp.path()))?;
            let app = tmp.path().join("Payload").join(format!("{}.app", p.name));
            run(Command::new(tool("xcrun")?)
                .args(["devicectl", "device", "install", "app", "--device", id])
                .arg(&app))?;
            run(Command::new(tool("xcrun")?).args([
                "devicectl",
                "device",
                "process",
                "launch",
                "--terminate-existing",
                "--device",
                id,
                &super::apple::bundle_id(&app)?,
            ]))
        }
        Platform::Ios | Platform::Tvos | Platform::Watchos => {
            let selected = select_simulator(p.platform, id, &p.min, &list_apple(true)?)?;
            let id = selected.id.as_str();
            if selected.state != "Booted" {
                run(Command::new(tool("xcrun")?).args(["simctl", "bootstatus", id, "-b"]))?;
            }
            run(Command::new(tool("xcrun")?)
                .args(["simctl", "install", id])
                .arg(artifact))?;
            run(Command::new(tool("xcrun")?).args([
                "simctl",
                "launch",
                "--terminate-running-process",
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
        Platform::Web => bail!("use the web preview server to launch a browser build"),
        Platform::Macos => {
            let mut open = Command::new("open");
            open.arg(artifact);
            if !args.is_empty() {
                open.args(["-n", "--args"]).args(args);
            }
            run(&mut open)
        }
        Platform::Windows | Platform::Linux | Platform::Freebsd => run(Command::new(artifact).args(args)),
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

#[cfg(test)]
mod apple_device_tests {
    use super::*;
    #[test]
    fn simulator_selection_is_scoped_to_os_and_minimum() {
        let devices = serde_json::json!({"devices":{
            "com.apple.CoreSimulator.SimRuntime.iOS-26-0":[{"udid":"iphone","name":"Phone","state":"Booted"}],
            "com.apple.CoreSimulator.SimRuntime.tvOS-26-0":[{"udid":"tv","name":"TV","state":"Shutdown"}],
            "com.apple.CoreSimulator.SimRuntime.watchOS-11-0":[{"udid":"old","name":"Watch 1"}],
            "com.apple.CoreSimulator.SimRuntime.watchOS-26-0":[{"udid":"watch","name":"Watch 2","state":"Booted"}]
        }});
        assert_eq!(
            select_simulator(Platform::Tvos, None, "15.0", &devices)
                .unwrap()
                .id,
            "tv"
        );
        assert_eq!(
            select_simulator(Platform::Watchos, None, "26.0", &devices)
                .unwrap()
                .id,
            "watch"
        );
        assert!(select_simulator(Platform::Watchos, Some("iphone"), "26.0", &devices).is_err());
        assert!(select_simulator(Platform::Watchos, Some("old"), "26.0", &devices).is_err());
    }

    #[test]
    fn prefer_a_running_device_then_the_newest_runtime() {
        let mut list = serde_json::json!({"devices":{
            "com.apple.CoreSimulator.SimRuntime.tvOS-26-0":[{"udid":"old","name":"TV","state":"Shutdown"}],
            "com.apple.CoreSimulator.SimRuntime.tvOS-27-0":[{"udid":"new","name":"TV","state":"Shutdown"}]
        }});
        let choose = |id: Option<&str>, list: &serde_json::Value| {
            select_simulator(Platform::Tvos, id, "15.0", list).map(|device| device.id)
        };
        assert_eq!(choose(None, &list).unwrap(), "new");
        assert_eq!(choose(Some("old"), &list).unwrap(), "old");
        assert!(choose(Some("TV"), &list).is_err());
        list["devices"]["com.apple.CoreSimulator.SimRuntime.tvOS-26-0"][0]["state"] =
            "Booted".into();
        assert_eq!(choose(None, &list).unwrap(), "old");
        list["devices"]["com.apple.CoreSimulator.SimRuntime.tvOS-27-0"][0]["state"] =
            "Booted".into();
        assert!(choose(None, &list).is_err());
    }
}
