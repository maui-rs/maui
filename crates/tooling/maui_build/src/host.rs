//! Export host sources as a self-contained Gradle module or TS entry point.
mod resources;
use super::{Platform, Plugin};
use anyhow::{Context, Result, ensure};
pub(super) use resources::install_harmony;
use std::{collections::BTreeMap, fs, path::Path};

pub(super) fn export(
    plugins: &[Plugin],
    platform: Platform,
    minimum: Option<&str>,
    dir: &Path,
) -> Result<()> {
    ensure!(
        matches!(
            platform,
            Platform::Android | Platform::Ohos | Platform::MpWechat
        ),
        "use --platform android, ohos or mp-wechat to export host code"
    );
    write(plugins, platform, minimum, dir, false)
}

pub(super) fn write(
    plugins: &[Plugin],
    platform: Platform,
    minimum: Option<&str>,
    dir: &Path,
    allow_empty: bool,
) -> Result<()> {
    let mut files = BTreeMap::new();
    let mut classes = Vec::new();
    let mut resources = resources::Resources::default();
    let mut artifacts = std::collections::BTreeSet::new();
    let mut entries = String::new();
    let mut routes = String::new();
    let mut views = String::new();
    let mut detach = String::new();
    for plugin in plugins {
        match plugin.status(platform, minimum)? {
            super::Support::Overridden
            | super::Support::Unsupported
            | super::Support::Excluded
            | super::Support::Disabled => {
                continue;
            }
            super::Support::Requires(min) => anyhow::bail!("{} requires {min}", plugin.name),
            super::Support::Supported => {}
        }
        let config = &plugin.platforms[platform.name()];
        let Some(entry) = config["entry"].as_str() else {
            continue;
        };
        let entry = plugin
            .providers
            .get(&platform)
            .unwrap_or(&plugin.manifest)
            .parent()
            .context("manifest directory")?
            .join(entry);
        let mut source = fs::read_to_string(&entry)?;
        let name = if platform == Platform::Android {
            config["default-package"].as_str().unwrap_or(&plugin.name)
        } else {
            &plugin.interface
        }
        .replace(['-', '.'], "_");
        ensure!(
            !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'),
            "invalid host identifier"
        );
        let path = if platform == Platform::Android {
            let namespace = config["namespace"]
                .as_str()
                .context("missing Kotlin plugin namespace")?;
            for dep in config["dependencies"].as_array().into_iter().flatten() {
                let dep = dep.as_str().context("expected a Maven coordinate")?;
                validate_coordinate(dep)?;
                artifacts.insert(dep.to_owned());
            }
            let root = entry.parent().context("missing Android plugin directory")?;
            resources.android(root, &name, namespace, minimum, &mut files)?;
            for (source_set, extension) in [("kotlin", "kt"), ("java", "java")] {
                let dest = format!("src/main/{source_set}/{name}");
                copy_modules(root, &entry, &dest, &mut files, &[extension])?;
            }
            classes.push(format!("{namespace}.PlatformPlugin"));
            format!("src/main/kotlin/{name}/PlatformPlugin.kt")
        } else if platform == Platform::Ohos {
            ensure!(
                entry.extension().is_some_and(|e| e == "ets"),
                "expected an ArkTS source"
            );
            let root = entry.parent().context("missing ArkTS adapter directory")?;
            resources.harmony(root, &name)?;
            copy_modules(root, &entry, &name, &mut files, &["ts", "ets"])?;
            let module = entry
                .file_stem()
                .and_then(|s| s.to_str())
                .context("invalid ArkTS name")?;
            ensure!(
                module
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b)),
                "invalid adapter file name"
            );
            entries.push_str(&format!(
                "import * as plugin_{name} from './{name}/{module}'\n"
            ));
            routes.push_str(&format!(
                "    case '{}': return plugin_{name}.invoke(call.method, call.args, context, ui)\n",
                plugin.interface
            ));
            if config["detach"] == true {
                detach.push_str(&format!("  plugin_{name}.detach()\n"));
            }
            if config["view"] == true {
                views.push_str(&format!("  plugin_{name}.MauiPluginView()\n"));
            }
            format!("{name}/{module}.ets")
        } else {
            let root = entry.parent().context("missing WeChat adapter directory")?;
            let module = entry
                .file_stem()
                .and_then(|s| s.to_str())
                .context("missing adapter name")?;
            ensure!(
                entry.extension().is_some_and(|e| e == "ts")
                    && module
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)),
                "invalid adapter file name"
            );
            // Keep relative imports within a private directory per plugin. A
            // single-file plugin still exports its original source at name.ts.
            let count = files.len();
            copy_modules(root, &entry, &name, &mut files, &["ts"])?;
            if files.len() != count {
                files.insert(format!("{name}/{module}.ts"), source);
                source = format!("export * from './{name}/{module}'\n");
            }
            entries.push_str(&format!("export * as plugin_{name} from './{name}'\n"));
            format!("{name}.ts")
        };
        ensure!(files.insert(path, source).is_none(), "duplicate host path");
    }
    ensure!(
        allow_empty || !files.is_empty(),
        "no matching native host sources"
    );
    if platform == Platform::Android {
        let dependencies = artifacts
            .iter()
            .map(|artifact| format!("    implementation(\"{artifact}\")\n"))
            .collect::<String>();
        let has_java = files.keys().any(|path| path.starts_with("src/main/java/"));
        let (settings, attach, modules) = resources.gradle();
        let dependencies = dependencies + &modules;
        if !artifacts.is_empty() || has_java || !settings.is_empty() {
            let mut init = settings;
            init.push_str(
                "gradle.beforeProject { project ->\n  if (project.path == ':app') project.pluginManager.withPlugin('com.android.application') {\n",
            );
            if has_java {
                init.push_str("    project.android.sourceSets.main.java.srcDir(project.providers.gradleProperty('mauiPluginJava').get())\n");
            }
            init.push_str(&attach);
            for artifact in artifacts {
                init.push_str(&format!(
                    "    project.dependencies.add('implementation', '{artifact}')\n"
                ));
            }
            init.push_str("  }\n}\n");
            files.insert("maui-dependencies.gradle".into(), init);
        }
        let min = minimum.unwrap_or("21").parse::<u32>()?;
        files.insert(
            "build.gradle.kts".to_owned(),
            format!(
                r#"plugins {{ id("com.android.library") }}

android {{
    namespace = "rs.maui.generated"
    compileSdk = 36
    defaultConfig {{
        minSdk = {min}
        consumerProguardFiles("consumer-rules.pro")
    }}
}}
dependencies {{
{dependencies}}}
"#
            ),
        );
        files.insert(
            "consumer-rules.pro".to_owned(),
            std::iter::once("-keep class rs.maui.generated.MauiPluginHost { *; }\n".to_owned())
                .chain(
                    classes
                        .iter()
                        .map(|class| format!("-keep class {class} {{ *; }}\n")),
                )
                .collect(),
        );
        files.insert(
            "src/main/AndroidManifest.xml".to_owned(),
            "<manifest />\n".to_owned(),
        );
        files.insert(
            "src/main/kotlin/MauiPluginHost.kt".to_owned(),
            include_str!("../templates/native/MauiPluginHost.kt").to_owned(),
        );
        let mut registry =
            "package rs.maui.generated\n\nobject MauiPlugins {\n    fun attach() {\n".to_owned();
        let classes = classes
            .iter()
            .map(|class| kotlin_package(class))
            .collect::<Vec<_>>();
        for class in &classes {
            registry.push_str(&format!("        {class}.attach()\n"));
        }
        registry.push_str("    }\n\n    fun detach() {\n");
        for class in classes.iter().rev() {
            registry.push_str(&format!("        {class}.detach()\n"));
        }
        registry.push_str("    }\n}\n");
        files.insert("src/main/kotlin/MauiPlugins.kt".to_owned(), registry);
    } else if platform == Platform::Ohos {
        let code = include_str!("../templates/native/Plugins.ets")
            .replace("/*imports*/", &entries)
            .replace("/*cases*/", &routes)
            .replace("/*views*/", &views)
            .replace("/*detach*/", &detach);
        ensure!(
            files.insert("Plugins.ets".into(), code).is_none(),
            "reserved plugin name Plugins"
        );
    } else {
        ensure!(
            files.insert("index.ts".to_owned(), entries).is_none(),
            "plugin named index conflicts with the entry point"
        );
    }
    // A host directory may contain application code. Never replace it silently.
    fs::create_dir(dir)
        .with_context(|| format!("export needs a new directory: {}", dir.display()))?;
    for (name, source) in files {
        let file = dir.join(name);
        fs::create_dir_all(file.parent().context("host directory")?)?;
        fs::write(file, source)?;
    }
    resources.write(dir)
}

fn copy_modules(
    dir: &Path,
    entry: &Path,
    namespace: &str,
    files: &mut BTreeMap<String, String>,
    extensions: &[&str],
) -> Result<()> {
    ensure!(!dir.is_symlink(), "unexpected symlink in adapter directory");
    for item in fs::read_dir(dir)? {
        let item = item?;
        let path = item.path();
        let name = item.file_name();
        let name = name.to_str().context("invalid adapter path")?;
        if path == entry
            || name.starts_with('.')
            || matches!(
                name,
                "node_modules"
                    | "oh_modules"
                    | "target"
                    | "build"
                    | "dist"
                    | "resources"
                    | "res"
                    | "assets"
                    | "jniLibs"
            )
        {
            continue;
        }
        let dest = format!("{namespace}/{name}");
        let kind = item.file_type()?;
        if kind.is_dir() {
            copy_modules(&path, entry, &dest, files, extensions)?;
        } else if kind.is_file()
            && path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| extensions.contains(&ext))
        {
            ensure!(
                files.insert(dest, fs::read_to_string(path)?).is_none(),
                "duplicate adapter path"
            );
        }
    }
    Ok(())
}

/// Escape Kotlin keywords in source only. JNI and R8 use the binary name.
pub fn kotlin_package(package: &str) -> String {
    package
        .split('.')
        .map(android_package_segment)
        .collect::<Vec<_>>()
        .join(".")
}

fn android_package_segment(name: &str) -> String {
    match name {
        "as" | "break" | "class" | "continue" | "do" | "else" | "false" | "for" | "fun" | "if"
        | "in" | "interface" | "is" | "null" | "object" | "package" | "return" | "super"
        | "this" | "throw" | "true" | "try" | "typealias" | "typeof" | "val" | "var" | "when"
        | "while" => format!("`{name}`"),
        _ => name.to_owned(),
    }
}

pub(super) fn validate_coordinate(s: &str) -> Result<()> {
    ensure!(
        s.split(':').count() == 3
            && s.split(':').all(|part| part
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphanumeric)
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))),
        "expected group:artifact:version with a fixed version"
    );
    Ok(())
}
#[test]
fn only_fixed_maven_coordinates_enter_gradle() {
    assert!(validate_coordinate("androidx.browser:browser:1.9.0").is_ok());
    for bad in ["a:b:+", "a::1", "a:b:1')", "a:b:1:c", "a:b:1\n"] {
        assert!(validate_coordinate(bad).is_err());
    }
}

#[test]
fn nested_arkts_modules_are_only_copied_into_harmonyos_hosts() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let entry = dir.join("PlatformPlugin.ets");
    fs::create_dir(dir.join("builders")).unwrap();
    fs::write(&entry, "export function invoke() {}").unwrap();
    fs::write(dir.join("builders/Label.ets"), "export struct Label {}").unwrap();
    fs::write(dir.join("Bridge.ts"), "export const version = 1").unwrap();
    for arkts in [true, false] {
        let mut files = BTreeMap::new();
        let extensions: &[&str] = if arkts { &["ts", "ets"] } else { &["ts"] };
        copy_modules(dir, &entry, "sample", &mut files, extensions).unwrap();
        assert!(files.contains_key("sample/Bridge.ts"));
        assert_eq!(files.contains_key("sample/builders/Label.ets"), arkts);
        assert!(!files.contains_key("sample/PlatformPlugin.ets"));
    }
}

#[test]
fn android_helpers_use_separate_java_and_kotlin_source_sets() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let entry = root.join("PlatformPlugin.kt");
    fs::create_dir(root.join("files")).unwrap();
    for file in [
        "PlatformPlugin.kt",
        "Helper.kt",
        "files/Shared.java",
        "mod.rs",
        "label.ets",
    ] {
        fs::write(root.join(file), "").unwrap();
    }
    let mut files = BTreeMap::new();
    copy_modules(root, &entry, "java", &mut files, &["java"]).unwrap();
    copy_modules(root, &entry, "kotlin", &mut files, &["kt"]).unwrap();
    assert_eq!(
        files.keys().map(String::as_str).collect::<Vec<_>>(),
        ["java/files/Shared.java", "kotlin/Helper.kt"]
    );
}
