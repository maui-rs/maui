use super::{
    Build, Format, Platform,
    build::{Project, copy_tree, publish, run},
    tools::*,
};
use anyhow::{Context, Result, ensure};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

// ArkTS checks API availability against the packaged device types, even in a runtime branch.
fn harmony_surface(wearable: bool, can_read: bool) -> String {
    let crown = if wearable {
        ".onDigitalCrown((event: CrownEvent) => surface.crown(-event.degree))"
    } else {
        ""
    };
    // ArkTS checks read permission even in unreachable code. Keep writes
    // available without adding a sensitive permission to the default app.
    let read = if can_read {
        r#"const data = await board.getData()
      if (data.getRecordCount() === 0) {
        mauiHost.clipboardResult(id, 0)
      } else if (data.hasType(pasteboard.MIMETYPE_TEXT_PLAIN)) {
        mauiHost.clipboardResult(id, 0, data.getPrimaryText())
      } else {
        mauiHost.clipboardResult(id, 3)
      }"#
    } else {
        "mauiHost.clipboardResult(id, 2)"
    };
    include_str!("../templates/native/MauiSurface.ets")
        .replace("/*__CROWN_INPUT__*/", crown)
        .replace("/*__READ_PASTEBOARD__*/", read)
}

// Keep the developer's module, permissions and plugin declarations intact.
// Only the staged package is narrowed to the smart watch device family.
fn select_wearable(root: &Path) -> Result<()> {
    let path = root.join("entry/src/main/module.json5");
    let mut module: serde_json::Value = json5::from_str(&fs::read_to_string(&path)?)?;
    let types = module
        .get_mut("module")
        .and_then(|m| m.get_mut("deviceTypes"))
        .context("missing module.deviceTypes")?;
    ensure!(types.is_array(), "module.deviceTypes must be an array");
    *types = serde_json::json!(["wearable"]);
    fs::write(path, serde_json::to_vec_pretty(&module)?)?;
    Ok(())
}

pub(super) fn build(b: &Build, p: &Project) -> Result<PathBuf> {
    let android = p.platform == Platform::Android;
    let (bin, compiler, flags) = if android {
        let host = cfg_select! {target_os="macos"=>"darwin-x86_64",target_os="windows"=>"windows-x86_64",_=>"linux-x86_64"};
        let bin = ndk()?.join(format!("toolchains/llvm/prebuilt/{host}/bin"));
        (
            bin,
            format!("aarch64-linux-android{}-clang", p.min),
            "ANDROID_API_LEVEL",
        )
    } else {
        (
            ohos().join("llvm/bin"),
            "aarch64-unknown-linux-ohos-clang".into(),
            "OHOS_API_LEVEL",
        )
    };
    let cc = binary(bin.join(&compiler))
        .with_context(|| format!("missing {compiler} in {}", bin.display()))?;
    let ar = binary(bin.join("llvm-ar")).context("missing NDK llvm-ar")?;
    let target = p.platform.target();
    let key = target.replace('-', "_");
    let mut cmd = b.cargo("rustc");
    cmd.env(format!("CC_{key}"), &cc)
        .env(format!("AR_{key}"), ar)
        .env(format!("CARGO_TARGET_{}_LINKER", key.to_uppercase()), &cc)
        .env(flags, &p.min)
        .env("MAUI_BUILD_HOST", p.platform.name());
    if !android {
        // Cargo dependencies distinguish the SDK root from its native toolchain.
        cmd.env_remove("OHOS_NDK_HOME")
            .env("OHOS_SDK_NATIVE", ohos());
        cmd.env("MAUI_OHOS_WEARABLE", if b.wearable { "1" } else { "0" });
    }
    let lib = b.artifact(p, Some(target), &mut cmd)?;
    let mut output = p.out.join(p.platform.name());
    if b.wearable {
        output = output.join("wearable");
    }
    fs::create_dir_all(&output)?;
    let temp = tempfile::tempdir_in(&output)?;
    let dir = temp.path();
    let mode = if b.release { "release" } else { "debug" };
    if android {
        let libs = dir.join("jniLibs/arm64-v8a");
        fs::create_dir_all(&libs)?;
        fs::copy(lib, libs.join("libmaui_app.so"))?;
        if let Some(icon) = p.app_icon()? {
            icon.android(dir)?;
        }
        p.plugins(b, &dir.join("plugins"))?;
        fs::write(
            dir.join("plugins/src/main/kotlin/MauiActivity.kt"),
            include_str!("../templates/native/MauiActivity.kt"),
        )?;
        publish_android(temp, &output.join(mode))?;
        gradle(p, mode)
    } else {
        let stage = dir.join(&p.name);
        let dir = stage.as_path();
        copy_tree(&p.host(), dir, super::build::HostFiles::HarmonyProject)?;
        if b.wearable {
            select_wearable(dir)?;
        }
        if let Some(id) = &p.identity.identifier {
            let path = dir.join("AppScope/app.json5");
            let mut app: serde_json::Value = json5::from_str(&fs::read_to_string(&path)?)?;
            app["app"]["bundleName"] = id.as_str().into();
            fs::write(path, serde_json::to_vec_pretty(&app)?)?;
        }
        if let Some(name) = &p.identity.display_name {
            let path = dir.join("AppScope/resources/base/element/string.json");
            let mut resources: serde_json::Value = serde_json::from_slice(&fs::read(&path)?)?;
            let label = resources["string"]
                .as_array_mut()
                .and_then(|values| values.iter_mut().find(|s| s["name"] == "app_name"))
                .context("expected app_name in AppScope string.json")?;
            label["value"] = name.as_str().into();
            fs::write(path, serde_json::to_vec_pretty(&resources)?)?;
        }
        let surface = dir.join("entry/src/main/ets/maui");
        if surface.join("MauiSurface.d.ets").is_file() {
            ensure!(
                !surface.join("MauiSurface.ets").exists(),
                "maui/MauiSurface.ets is reserved for the MAUI host"
            );
            fs::remove_file(surface.join("MauiSurface.d.ets"))?;
            p.plugins(b, &surface.join("plugins"))?;
            super::host::install_harmony(&dir.join("entry"), &surface.join("plugins"))?;
            let bindings = dir.join("entry/src/main/cpp/types/libmaui_app/index.d.ts");
            if bindings.is_file() {
                let mut contents = fs::read_to_string(&bindings)?;
                if !contents.contains("takePluginBuffer(") {
                    contents.push('\n');
                    contents.push_str(include_str!("../templates/native/buffers.d.ts"));
                    fs::write(bindings, contents)?;
                }
            }
            let module = fs::read_to_string(dir.join("entry/src/main/module.json5"))?;
            let permissions = super::permissions::names(Platform::Ohos, false, &module)?;
            fs::write(
                surface.join("MauiSurface.ets"),
                harmony_surface(
                    b.wearable,
                    permissions.contains("ohos.permission.READ_PASTEBOARD"),
                ),
            )?;
        }
        if let Some(icon) = p.app_icon()? {
            icon.ohos(dir)?;
        }
        let libs = dir.join("entry/libs/arm64-v8a");
        fs::create_dir_all(&libs)?;
        fs::copy(lib, libs.join("libmaui_app.so"))?;
        let config = dir.join("build-profile.json5");
        let mut profile: serde_json::Value = json5::from_str(&fs::read_to_string(&config)?)?;
        let data: serde_json::Value =
            serde_json::from_slice(&fs::read(sdk().join("default/sdk-pkg.json"))?)?;
        let api: u32 = data["data"]["apiVersion"]
            .as_str()
            .context("SDK API version")?
            .parse()?;
        let version = data["data"]["platformVersion"]
            .as_str()
            .context("HarmonyOS SDK version")?;
        let level = p.min.parse::<u32>()?;
        ensure!(
            level <= api,
            "HarmonyOS API {level} requested, installed SDK is API {api}"
        );
        let target = if api >= 26 {
            version.to_owned()
        } else {
            format!("{version}({api})")
        };
        let product = &mut profile["app"]["products"][0];
        let required = match level {
            20..=22 => format!("6.0.{}({level})", level - 20),
            n if n == api => target.clone(),
            n if n >= 26 => format!("{n}.0.0"),
            n => {
                let declared = product["compatibleSdkVersion"]
                    .as_str()
                    .context("set compatibleSdkVersion in platforms/ohos/build-profile.json5")?;
                ensure!(
                    declared.ends_with(&format!("({n})")),
                    "set compatibleSdkVersion for API {n} in platforms/ohos/build-profile.json5"
                );
                declared.to_owned()
            }
        };
        product["compatibleSdkVersion"] = required.into();
        if product.get("targetSdkVersion").is_none() {
            product["targetSdkVersion"] = target.into();
        }
        if let Some(signing) = configured("MAUI_OHOS_SIGNING_CONFIG") {
            let config: serde_json::Value = serde_json::from_slice(&fs::read(signing)?)?;
            profile["app"]["products"][0]["signingConfig"] = config["name"]
                .as_str()
                .context("signing configuration needs a name")?
                .into();
            profile["app"]["signingConfigs"] = serde_json::json!([config]);
        }
        fs::write(&config, serde_json::to_vec_pretty(&profile)?)?;
        run(harmony("ohpm")?.current_dir(dir).arg("install"))?;
        let (task, scope, ext) = if p.format == Format::Hap {
            ("assembleHap", "module", "hap")
        } else {
            ("assembleApp", "project", "app")
        };
        let mut hvigor = harmony("hvigorw")?;
        hvigor.current_dir(dir).args([
            task,
            "--mode",
            scope,
            "-p",
            "product=default",
            "-p",
            &format!("buildMode={mode}"),
            "--no-daemon",
        ]);
        if p.format == Format::Hap {
            hvigor.args(["-p", "module=entry@default"]);
        }
        run(&mut hvigor)?;
        let path = if p.format == Format::Hap {
            dir.join("entry/build/default/outputs/default")
        } else {
            dir.join("build/outputs/default")
        };
        let artifact = output_file(&path, ext)?;
        let dest = output.join(mode);
        fs::create_dir_all(&dest)?;
        let target = dest.join(artifact.file_name().unwrap());
        fs::copy(&artifact, &target)?;
        Ok(target)
    }
}

fn gradle(p: &Project, mode: &str) -> Result<PathBuf> {
    let (task, folder, ext) = if p.format == Format::Apk {
        ("assemble", "apk", "apk")
    } else {
        ("bundle", "bundle", "aab")
    };
    let variant = if mode == "release" {
        "Release"
    } else {
        "Debug"
    };
    let mut cmd = Command::new(match binary(p.host().join("gradlew")) {
        Some(c) => c,
        None => tool("gradle")?,
    });
    if let Some(jdk) = java() {
        cmd.env("JAVA_HOME", jdk);
    }
    let dependencies = p
        .out
        .join("android")
        .join(mode)
        .join("generated/plugins/maui-dependencies.gradle");
    if dependencies.is_file() {
        let java = dependencies.with_file_name("src").join("main/java");
        if java.is_dir() {
            cmd.arg(format!(
                "-PmauiPluginJava={}",
                java.canonicalize()?.display()
            ));
        }
        cmd.arg(format!(
            "-PmauiPluginRoot={}",
            dependencies
                .parent()
                .context("plugin directory")?
                .canonicalize()?
                .display()
        ));
        cmd.arg("--init-script").arg(dependencies.canonicalize()?);
    }
    cmd.env("ANDROID_HOME", android())
        .current_dir(p.host())
        .arg(format!(":app:{task}{variant}"))
        .arg(format!("-PmauiMinSdk={}", p.min));
    if let Some(id) = &p.identity.identifier {
        cmd.arg(format!("-PmauiIdentifier={}", id.as_str()));
    }
    if let Some(name) = &p.identity.display_name {
        cmd.arg(format!("-PmauiName={name}"));
    }
    if std::env::var_os("MAUI_GRADLE_OFFLINE").is_some() {
        cmd.arg("--offline");
    }
    if configured("MAUI_ANDROID_KEYSTORE").is_some() {
        cmd.arg("--no-configuration-cache");
    }
    run(&mut cmd)?;
    let artifact = output_file(
        &p.host().join(format!("app/build/outputs/{folder}/{mode}")),
        ext,
    )?;
    let dest = p
        .out
        .join("android")
        .join(mode)
        .join(artifact.file_name().unwrap());
    fs::copy(artifact, &dest)?;
    if mode == "release" && configured("MAUI_ANDROID_KEYSTORE").is_none() {
        eprintln!(
            "Unsigned release. Set MAUI_ANDROID_KEYSTORE and signing credentials before distribution."
        )
    }
    Ok(dest)
}

fn output_file(dir: &Path, ext: &str) -> Result<PathBuf> {
    let mut artifacts = fs::read_dir(dir)
        .with_context(|| format!("missing outputs in {}", dir.display()))?
        .flatten()
        .map(|f| f.path())
        .filter(|p| p.extension().is_some_and(|s| s == ext))
        .collect::<Vec<_>>();
    artifacts.sort_by_key(|p| !p.to_string_lossy().ends_with(&format!("-signed.{ext}")));
    ensure!(!artifacts.is_empty(), "no {ext} in {}", dir.display());
    Ok(artifacts.remove(0))
}

/// Compile the N-API adapter with the selected HarmonyOS sysroot. Link the
/// object itself to keep its registration constructor even under section GC.
pub(super) fn link_ohos() -> Result<()> {
    let source = PathBuf::from(std::env::var_os("OUT_DIR").context("OUT_DIR")?).join("maui_host.c");
    fs::write(&source, include_str!("../templates/native/ohos.c"))?;
    for obj in cc::Build::new()
        .file(source)
        .pic(true)
        .try_compile_intermediates()?
    {
        println!("cargo:rustc-link-arg={}", obj.display());
    }
    println!("cargo:rustc-link-lib=ace_napi.z");
    println!("cargo:rustc-link-lib=native_window");
    Ok(())
}

fn publish_android(temp: tempfile::TempDir, variant: &Path) -> Result<()> {
    fs::create_dir_all(variant)?;
    publish(temp, &variant.join("generated"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_format_keeps_apk_and_removes_obsolete_plugins() -> Result<()> {
        let root = tempfile::tempdir()?;
        let variant = root.path().join("debug");
        let stage = tempfile::tempdir_in(root.path())?;
        fs::write(stage.path().join("removed.kt"), "obsolete")?;
        publish_android(stage, &variant)?;
        fs::write(variant.join("app-debug.apk"), "previous build")?;
        let stage = tempfile::tempdir_in(root.path())?;
        fs::write(stage.path().join("new.kt"), "new")?;
        publish_android(stage, &variant)?;
        assert_eq!(
            fs::read_to_string(variant.join("app-debug.apk"))?,
            "previous build"
        );
        assert!(!variant.join("generated/removed.kt").exists());
        assert!(variant.join("generated/new.kt").is_file());
        Ok(())
    }
}

#[cfg(test)]
mod wearable_tests {
    use super::*;
    #[test]
    fn only_wearable_builds_bind_the_digital_crown() {
        for wearable in [false, true] {
            let surface = harmony_surface(wearable, false);
            assert!(!surface.contains("board.getData()"));
            assert!(!surface.contains("__READ_PASTEBOARD__"));
            assert!(surface.contains("board.setData("));
            assert!(harmony_surface(wearable, true).contains("board.getData()"));
            assert_eq!(surface.contains(".onDigitalCrown("), wearable);
            assert!(surface.contains(".onTouch("));
            for id in ["maui-textarea", "maui-input"] {
                assert_eq!(surface.matches(&format!(".id('{id}')")).count(), 1);
            }
            assert!(
                surface.contains("requestFocus(this.multiline ? 'maui-textarea' : 'maui-input')")
            );
            assert!(!surface.contains("__CROWN_INPUT__"));
        }
    }

    #[test]
    fn device_selection_preserves_native_configuration() {
        let dir = tempfile::tempdir().unwrap();
        let entry = dir.path().join("entry/src/main");
        fs::create_dir_all(&entry).unwrap();
        let path = entry.join("module.json5");
        fs::write(&path, "{module:{deviceTypes:['phone','tablet'],requestPermissions:[{name:'ohos.permission.INTERNET'}]}}").unwrap();
        select_wearable(dir.path()).unwrap();
        let value: serde_json::Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        assert_eq!(
            value["module"]["deviceTypes"],
            serde_json::json!(["wearable"])
        );
        assert_eq!(
            value["module"]["requestPermissions"][0]["name"],
            "ohos.permission.INTERNET"
        );
    }
}
