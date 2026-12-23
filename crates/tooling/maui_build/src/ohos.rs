//! One HarmonyOS binary is shared by every device type in its HAP.
use super::{Platform, Plugin, build::host_path};
use anyhow::{Context, Result, ensure};
use serde_json::{Map, Value, json};
use std::{fs, path::Path};

pub(super) const REGULAR: &str = "22";
pub(super) const WEARABLE: &str = "20";
const DEVICES: [&str; 3] = ["phone", "tablet", "2in1"];

fn floor(device: &str) -> Result<u32> {
    if device == "wearable" {
        Ok(WEARABLE.parse()?)
    } else {
        ensure!(
            DEVICES.contains(&device),
            "unknown HarmonyOS device type: {device}"
        );
        Ok(REGULAR.parse()?)
    }
}

fn level(value: &Value) -> Result<u32> {
    value
        .as_str()
        .and_then(|s| s.parse().ok())
        .filter(|n| *n > 0)
        .context("expected a positive HarmonyOS API level as a string")
}

// Expand the shorthand before federated provider selection. An explicit
// min-version applies to every device, including watches.
pub(super) fn normalize(fields: &mut Map<String, Value>) -> Result<()> {
    let common = fields.get("min-version").map(level).transpose()?;
    let mut devices = Map::new();
    if let Some(entry) = fields.remove("devices") {
        ensure!(
            common.is_none(),
            "use either ohos.devices or ohos.min-version"
        );
        let declared = entry
            .as_object()
            .filter(|v| !v.is_empty())
            .context("ohos.devices must map device types to minimum API levels")?;
        for (name, api) in declared {
            let minimum = level(api)?.max(floor(name)?);
            devices.insert(name.clone(), json!(minimum.to_string()));
        }
    } else {
        for name in DEVICES.into_iter().chain(["wearable"]) {
            let minimum = common.unwrap_or_default().max(floor(name)?);
            devices.insert(name.to_owned(), json!(minimum.to_string()));
        }
    }
    fields.insert("devices".into(), Value::Object(devices));
    Ok(())
}

pub(super) fn devices(root: &Path, wearable: bool, build: bool) -> Result<Vec<String>> {
    if wearable {
        return Ok(vec!["wearable".into()]);
    }
    let path = host_path(root, Platform::Ohos).join("entry/src/main/module.json5");
    // Inspecting a standalone plugin does not require an application.
    if !path.try_exists()? {
        return Ok(DEVICES.map(String::from).into());
    }
    if build {
        println!("cargo:rerun-if-changed={}", path.display());
    }
    let manifest: Value = json5::from_str(&fs::read_to_string(&path)?)?;
    let selected: Vec<String> =
        serde_json::from_value(manifest["module"]["deviceTypes"].clone())
            .context("expected module.deviceTypes in platforms/ohos/entry/src/main/module.json5")?;
    ensure!(
        !selected.is_empty() && selected.iter().all(|d| DEVICES.contains(&d.as_str())),
        "module.deviceTypes must contain phone, tablet or 2in1. Use --wearable for smartwatches"
    );
    Ok(selected)
}

// A HAP has one manifest. Permissions and the API floor cover the union of
// providers selected for its devices. Registration is narrower at runtime.
pub(super) fn select(plugin: &mut Plugin, package: &[String], active: &[&str]) -> Result<()> {
    if active.is_empty() {
        let devices = &plugin.platforms["ohos"]["devices"];
        if package.iter().any(|name| devices.get(name).is_some()) {
            plugin.overridden = true;
        } else {
            plugin.platforms.remove("ohos");
        }
        return Ok(());
    }
    let config = plugin
        .platforms
        .get_mut("ohos")
        .context("missing HarmonyOS provider")?;
    let mut minimum = 0;
    for device in active {
        minimum = minimum.max(level(&config["devices"][*device])?);
    }
    config["min-version"] = json!(minimum.to_string());
    if active.len() != package.len() {
        config["active-devices"] = json!(active);
    }
    Ok(())
}

pub(super) fn guard(plugin: &Plugin) -> Option<String> {
    // The strings come from the allowlist checked by devices(), never raw TOML.
    let devices = plugin.platforms.get("ohos")?["active-devices"].as_array()?;
    let names = devices
        .iter()
        .map(Value::to_string)
        .collect::<Vec<_>>()
        .join(" | ");
    Some(format!(
        "matches!(::maui::plugin::ohos::device_type(), {names})"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choose_a_provider_for_each_device_in_one_package() -> Result<()> {
        use crate::providers::Graph;
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let package = |name: &str, devices: Value| {
            json!({
                "name": name, "id": name, "manifest_path": root.join("Cargo.toml"),
                "targets": [{"crate_types":["lib"],"src_path":root.join("src/lib.rs")}],
                "dependencies": [{"name":"maui_plugin","kind":null}],
                "metadata": {"maui":{"platforms":["ohos"], "plugin":{"implements":"location",
                    "ohos":{"devices":devices}}}}
            })
        };
        let graph = json!({
            "packages": [
                package("handheld",json!({"phone":"22","wearable":"20"})),
                package("desktop",json!({"2in1":"22","tablet":"23"}))
            ],
            "resolve":{"nodes":[]}
        });
        let resolver = Graph::new(&graph)?;
        let plugins = || -> Result<Vec<Plugin>> {
            ["handheld", "desktop"]
                .iter()
                .map(|&name| {
                    Plugin::parse(resolver.packages[name], name)?.context("missing test plugin")
                })
                .collect()
        };
        let devices = DEVICES.map(String::from);
        let mut regular = plugins()?;
        resolver.select(&mut regular, Platform::Ohos, &Value::Null, Some(&devices))?;
        assert_eq!(regular[0].platforms["ohos"]["min-version"], "22");
        assert_eq!(regular[1].platforms["ohos"]["min-version"], "23");
        assert_eq!(
            guard(&regular[0]).as_deref(),
            Some(r#"matches!(::maui::plugin::ohos::device_type(), "phone")"#)
        );
        assert_eq!(
            regular[1].platforms["ohos"]["active-devices"],
            json!(["tablet", "2in1"])
        );
        let mut watch = plugins()?;
        resolver.select(
            &mut watch,
            Platform::Ohos,
            &Value::Null,
            Some(&["wearable".into()]),
        )?;
        assert_eq!(watch[0].platforms["ohos"]["min-version"], "20");
        assert!(guard(&watch[0]).is_none());
        assert!(!watch[1].platforms.contains_key("ohos"));
        let mut conflict = plugins()?;
        conflict[1].platforms.get_mut("ohos").unwrap()["devices"]["phone"] = json!("22");
        assert!(
            resolver
                .select(&mut conflict, Platform::Ohos, &Value::Null, Some(&devices))
                .is_err()
        );
        let prefer_phone = json!({"ohos":{"location":"handheld"}});
        resolver.select(&mut conflict, Platform::Ohos, &prefer_phone, Some(&devices))?;
        assert_eq!(
            conflict[1].platforms["ohos"]["active-devices"],
            json!(["tablet", "2in1"])
        );
        Ok(())
    }

    #[test]
    fn separate_device_minimums() {
        assert!(Platform::Ohos.validate_for("20", true).is_ok());
        assert!(Platform::Ohos.validate_for("19", true).is_err());
        assert!(Platform::Ohos.validate_for("21", false).is_err());
        assert!(Platform::Ohos.validate_for("22", false).is_ok());
        assert!(Platform::Ohos.validate_for("22.0", false).is_err());
        assert!(Platform::Android.validate_for("22", true).is_err());
        let mut fields = json!({"min-version":"21"});
        normalize(fields.as_object_mut().unwrap()).unwrap();
        assert_eq!(
            fields["devices"],
            json!({"phone":"22","tablet":"22","2in1":"22","wearable":"21"})
        );
    }

    #[test]
    fn invalid_device_limits_are_not_silently_ignored() {
        for mut value in [
            json!({"devices":{}}),
            json!({"devices":{"watch":"20"}}),
            json!({"devices":{"wearable":20}}),
            json!({"devices":{"phone":"21.1"}}),
            json!({"devices":{"wearable":"20"},"min-version":"22"}),
        ] {
            assert!(normalize(value.as_object_mut().unwrap()).is_err());
        }
    }
}
