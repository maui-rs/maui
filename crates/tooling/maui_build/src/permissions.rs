//! Validate native declarations for the selected implementations. Never grant
//! permissions or write usage descriptions on behalf of a plugin.
use super::{Platform, Plugin, Support};
use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;
use std::{collections::BTreeSet, fs, path::Path};

pub(super) fn validate(platform: Platform, key: &str, list: &Value) -> Result<()> {
    let allowed = match platform {
        Platform::Macos | Platform::Ios | Platform::Tvos | Platform::Watchos => true,
        Platform::Android | Platform::Ohos | Platform::Windows | Platform::MpWechat => {
            key == "permissions"
        }
        Platform::Linux | Platform::Freebsd | Platform::Web => false,
    };
    ensure!(allowed, "unsupported {key} on {}", platform.name());
    let mut seen = BTreeSet::new();
    for v in list
        .as_array()
        .with_context(|| format!("{key} must be an array"))?
    {
        let item = v.as_str().context("expected a permission name")?;
        ensure!(
            !item.is_empty()
                && item
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b))
                && seen.insert(item),
            "invalid or duplicate {key} entry {item:?}"
        );
    }
    Ok(())
}

fn present(v: &Value) -> bool {
    v.as_str().is_some_and(|s| !s.trim().is_empty())
}

pub(super) fn names(
    platform: Platform,
    entitlements: bool,
    input: &str,
) -> Result<BTreeSet<String>> {
    let mut names = BTreeSet::new();
    match platform {
        Platform::Ohos => {
            let module: Value = json5::from_str(input)?;
            for permission in module["module"]["requestPermissions"]
                .as_array()
                .into_iter()
                .flatten()
            {
                if let Some(name) = permission["name"].as_str() {
                    names.insert(name.into());
                }
            }
        }
        Platform::MpWechat => {
            let app: Value = serde_json::from_str(input)?;
            for (scope, value) in app["permission"].as_object().into_iter().flatten() {
                if present(&value["desc"]) {
                    names.insert(scope.clone());
                }
            }
            for value in app["requiredPrivateInfos"].as_array().into_iter().flatten() {
                if let Some(name) = value.as_str() {
                    names.insert(name.into());
                }
            }
        }
        Platform::Macos | Platform::Ios | Platform::Tvos | Platform::Watchos => {
            let doc = roxmltree::Document::parse_with_options(
                input,
                roxmltree::ParsingOptions {
                    allow_dtd: true,
                    ..Default::default()
                },
            )?;
            let dict = doc
                .root_element()
                .first_element_child()
                .filter(|n| n.has_tag_name("dict"))
                .context("expected a property list dictionary")?;
            for key in dict.children().filter(|n| n.has_tag_name("key")) {
                let value = key.next_sibling_element().context("missing plist value")?;
                let text = value.has_tag_name("string")
                    && value.text().is_some_and(|v| !v.trim().is_empty());
                if text
                    || (entitlements
                        && (value.has_tag_name("true")
                            || (matches!(value.tag_name().name(), "array" | "dict")
                                && value.first_element_child().is_some())))
                {
                    names.insert(key.text().context("empty plist key")?.into());
                }
            }
        }
        Platform::Android => {
            const ANDROID: &str = "http://schemas.android.com/apk/res/android";
            const TOOLS: &str = "http://schemas.android.com/tools";
            let doc = roxmltree::Document::parse(input)?;
            ensure!(
                doc.root_element().has_tag_name("manifest"),
                "expected Android manifest"
            );
            for node in doc
                .root_element()
                .children()
                .filter(|n| n.has_tag_name("uses-permission"))
            {
                if !matches!(
                    node.attribute((TOOLS, "node")),
                    Some("remove" | "removeAll")
                ) && let Some(name) = node.attribute((ANDROID, "name"))
                {
                    names.insert(name.into());
                }
            }
        }
        Platform::Windows => {
            let doc = roxmltree::Document::parse(input)?;
            for node in doc
                .root_element()
                .children()
                .filter(|n| n.tag_name().name() == "Capabilities")
                .flat_map(|n| n.children())
            {
                if matches!(
                    node.tag_name().name(),
                    "Capability" | "DeviceCapability" | "CustomCapability"
                ) && let Some(name) = node.attribute("Name")
                {
                    names.insert(name.into());
                }
            }
        }
        Platform::Web | Platform::Linux | Platform::Freebsd => {}
    }
    Ok(names)
}

pub(super) fn check(
    plugins: &[Plugin],
    platform: Platform,
    minimum: Option<&str>,
    host: &Path,
    cargo: bool,
) -> Result<()> {
    let mut missing = Vec::new();
    for key in ["permissions", "entitlements"] {
        let mut requests = Vec::new();
        for plugin in plugins {
            match plugin.status(platform, minimum)? {
                Support::Requires(v) => {
                    bail!("{} on {} requires {v}", plugin.name, platform.name())
                }
                Support::Overridden
                | Support::Disabled
                | Support::Excluded
                | Support::Unsupported => continue,
                Support::Supported => {}
            }
            let config = &plugin.platforms[platform.name()];
            let provider = config["default-package"].as_str().unwrap_or(&plugin.name);
            for value in config[key].as_array().into_iter().flatten() {
                requests.push((provider, value.as_str().context("invalid permission")?));
            }
        }
        if requests.is_empty() {
            continue;
        }
        let file = match platform {
            Platform::Macos | Platform::Ios | Platform::Tvos | Platform::Watchos
                if key == "entitlements" =>
            {
                "Entitlements.plist"
            }
            Platform::Macos | Platform::Ios | Platform::Tvos | Platform::Watchos => "Info.plist",
            Platform::Android => "app/src/main/AndroidManifest.xml",
            Platform::Ohos => "entry/src/main/module.json5",
            Platform::Windows => "AppxManifest.xml",
            Platform::MpWechat => "app.json",
            Platform::Linux | Platform::Web | Platform::Freebsd => unreachable!(),
        };
        let path = host.join(file);
        if cargo {
            println!("cargo:rerun-if-changed={}", path.display());
        }
        let declared = if path.try_exists()? {
            names(platform, key == "entitlements", &fs::read_to_string(&path)?)
                .with_context(|| format!("invalid {}", path.display()))?
        } else {
            BTreeSet::new()
        };
        for (provider, requirement) in requests {
            if !declared.contains(requirement) {
                missing.push(format!(
                    "{provider} requires {requirement} in {}",
                    path.display()
                ));
            }
        }
    }
    ensure!(
        missing.is_empty(),
        "Missing {} plugin declarations\n{}\nUse `maui platform init {}` to restore missing files, then edit the declarations.",
        platform.name(),
        missing.join("\n"),
        platform.name()
    );
    Ok(())
}
