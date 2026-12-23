//! Export host sources as a self-contained Gradle module or TS entry point.
use super::{Platform, Plugin};
use anyhow::{Context, Result, ensure};
use std::{collections::BTreeMap, fs, path::Path};

pub(super) fn export(
    plugins: &[Plugin],
    platform: Platform,
    minimum: Option<&str>,
    dir: &Path,
) -> Result<()> {
    ensure!(
        matches!(platform, Platform::Android | Platform::MpWechat),
        "use --platform android or mp-wechat to export host code"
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
    let mut entries = String::new();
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
            classes.push(format!("{namespace}.PlatformPlugin"));
            format!("src/main/kotlin/{name}/PlatformPlugin.kt")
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
            copy_modules(root, &entry, &name, &mut files)?;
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
"#
            ),
        );
        files.insert(
            "consumer-rules.pro".to_owned(),
            classes
                .iter()
                .map(|class| format!("-keep class {class} {{ *; }}\n"))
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
    Ok(())
}

fn copy_modules(
    dir: &Path,
    entry: &Path,
    namespace: &str,
    files: &mut BTreeMap<String, String>,
) -> Result<()> {
    ensure!(!dir.is_symlink(), "unexpected symlink in adapter directory");
    for item in fs::read_dir(dir)? {
        let item = item?;
        let path = item.path();
        let name = item.file_name();
        let name = name.to_str().context("invalid adapter path")?;
        if path == entry
            || name.starts_with('.')
            || matches!(name, "node_modules" | "target" | "build" | "dist")
        {
            continue;
        }
        let dest = format!("{namespace}/{name}");
        let kind = item.file_type()?;
        if kind.is_dir() {
            copy_modules(&path, entry, &dest, files)?;
        } else if kind.is_file() && path.extension().is_some_and(|s| s == "ts") {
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
