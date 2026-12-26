//! Follow only normal Cargo edges. A platform implementation may be in a registry,
//! a Git checkout or a different workspace from the public package.
use super::{Mode, Platform, Plugin, Support};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub(super) struct Graph<'a> {
    pub(super) packages: BTreeMap<&'a str, &'a Value>,
    nodes: BTreeMap<&'a str, &'a Value>,
}

impl<'a> Graph<'a> {
    pub(super) fn new(graph: &'a Value) -> Result<Self> {
        let by_id = |items: &'a Value| -> Result<BTreeMap<_, _>> {
            items
                .as_array()
                .context("missing Cargo graph")?
                .iter()
                .map(|item| Ok((item["id"].as_str().context("missing package id")?, item)))
                .collect()
        };
        Ok(Self {
            packages: by_id(&graph["packages"])?,
            nodes: by_id(&graph["resolve"]["nodes"])?,
        })
    }

    pub(super) fn deps(&self, id: &str) -> Result<&'a [Value]> {
        Ok(self.nodes.get(id).context("missing Cargo node")?["deps"]
            .as_array()
            .context("missing dependencies")?)
    }

    /// Rust cannot name an arbitrary transitive dependency. Follow only
    /// libraries which opt in and publicly re-export their dependency aliases.
    pub(super) fn plugin_edges(&self, root: &'a str) -> Result<Vec<(String, &'a Value, bool)>> {
        let mut queue = std::collections::VecDeque::from([(root, String::new(), false)]);
        let mut visited = std::collections::BTreeSet::new();
        let mut result = Vec::new();
        while let Some((id, prefix, conditional)) = queue.pop_front() {
            if !visited.insert(id) {
                continue;
            }
            let package = self.packages[id];
            let mut exports = std::collections::BTreeSet::new();
            if id != root {
                let Some(list) = package["metadata"]["maui"].get("export-plugins") else {
                    continue;
                };
                for entry in list
                    .as_array()
                    .context("export-plugins must be an array of dependency aliases")?
                {
                    let alias = entry.as_str().context("invalid exported alias")?;
                    ensure!(exports.insert(alias), "duplicate plugin export {alias}");
                    let declared = package["dependencies"]
                        .as_array()
                        .context("missing dependency declarations")?
                        .iter()
                        .any(|d| {
                            d["kind"].is_null()
                                && d["rename"]
                                    .as_str()
                                    .or(d["name"].as_str())
                                    .is_some_and(|n| n.replace('-', "_") == alias)
                        });
                    ensure!(
                        declared,
                        "{} exports unknown plugin dependency {alias}",
                        package["name"]
                    );
                }
            }
            for dep in self.deps(id)? {
                let alias = dep["name"].as_str().context("missing dependency name")?;
                if id != root && !exports.contains(alias) {
                    continue;
                }
                let kinds = dep["dep_kinds"]
                    .as_array()
                    .context("missing dependency kinds")?;
                if !kinds.iter().any(|k| k["kind"].is_null()) {
                    continue;
                }
                let target_specific = conditional
                    || !kinds
                        .iter()
                        .any(|k| k["kind"].is_null() && k["target"].is_null());
                let child = dep["pkg"].as_str().context("missing package id")?;
                let path = format!("{prefix}{alias}");
                let target = self
                    .packages
                    .get(child)
                    .context("missing plugin dependency")?;
                // A local library can start re-exporting plugins on a metadata-only edit.
                if target["source"].is_null() || target["metadata"]["maui"].is_object() {
                    result.push((path.clone(), *target, target_specific));
                }
                if target["metadata"]["maui"].get("export-plugins").is_some() {
                    queue.push_back((child, format!("{path}::"), target_specific));
                }
            }
        }
        Ok(result)
    }

    fn dependency(&self, id: &str, name: &str) -> Result<Option<&'a Value>> {
        let mut found = None;
        for dep in self.deps(id)? {
            if !dep["dep_kinds"]
                .as_array()
                .context("missing kinds")?
                .iter()
                .any(|k| k["kind"].is_null())
            {
                continue;
            }
            let child = self.packages[dep["pkg"].as_str().context("missing package id")?];
            if child["name"] == name {
                ensure!(
                    found.is_none(),
                    "ambiguous implementation dependency {name}"
                );
                found = Some(child);
            }
        }
        Ok(found)
    }

    // Compare Cargo package IDs, including sources. A path and a registry
    // package can have identical versions but define distinct Services types.
    // Run after target filtering and provider selection, never on the catalog.
    pub(super) fn check_sdks(
        &self,
        root: &str,
        plugins: &[Plugin],
        platform: Platform,
        mode: &Mode<'_>,
    ) -> Result<()> {
        let mut first = None;
        let mut bind = |owner: &'a Value, sdk: &'a Value| -> Result<()> {
            let owner = owner["name"].as_str().context("missing package name")?;
            let resolved = sdk["id"].as_str().context("missing SDK package id")?;
            if let Some((name, id)) = first {
                ensure!(
                    resolved == id,
                    "maui_plugin conflict on {}. {name} uses {id}, but {owner} uses {resolved}. Use the same SDK version and source. Check cargo tree -d",
                    platform.name()
                );
            } else {
                first = Some((owner, resolved));
            }
            Ok(())
        };
        let framework = self.dependency(root, "maui")?;
        if matches!(mode, Mode::Build | Mode::Check(_)) && !plugins.is_empty() {
            ensure!(
                framework.is_some(),
                "the generated registrant requires maui with the plugins feature"
            );
        }
        if let Some(maui) = framework {
            let id = maui["id"].as_str().context("missing MAUI package id")?;
            if let Some(sdk) = self.dependency(id, "maui_plugin")? {
                bind(maui, sdk)?;
            } else {
                ensure!(
                    !matches!(mode, Mode::Build | Mode::Check(_)) || plugins.is_empty(),
                    "enable the plugins feature on maui"
                );
            }
        }
        if let Some(sdk) = self.dependency(root, "maui_plugin")? {
            bind(self.packages[root], sdk)?;
        }
        for plugin in plugins {
            if !matches!(plugin.status(platform, None)?, Support::Supported) {
                continue;
            }
            let public = self.packages[plugin.id.as_str()];
            let provider = plugin.platforms[platform.name()]["default-package"]
                .as_str()
                .map(|name| {
                    self.dependency(&plugin.id, name)
                        .and_then(|p| p.context("missing selected provider"))
                })
                .transpose()?;
            for owner in std::iter::once(public).chain(provider) {
                let id = owner["id"].as_str().context("missing plugin package id")?;
                let sdk = self.dependency(id, "maui_plugin")?.with_context(|| {
                    format!(
                        "{} needs a normal dependency on maui_plugin to register on {}",
                        owner["name"],
                        platform.name()
                    )
                })?;
                bind(owner, sdk)?;
                if matches!(mode, Mode::Check(_) | Mode::Package(_))
                    && id == provider.unwrap_or(public)["id"]
                {
                    let config = &plugin.platforms[platform.name()];
                    let dir = std::path::Path::new(
                        owner["manifest_path"]
                            .as_str()
                            .context("missing plugin manifest")?,
                    )
                    .parent()
                    .context("missing manifest directory")?;
                    if config["backend"] == "swiftpm" {
                        let package = [
                            dir.join("platforms").join(platform.name()),
                            dir.join("platforms/apple"),
                            dir.to_owned(),
                        ];
                        ensure!(
                            package.iter().any(|p| p.join("Package.swift").is_file()),
                            "{}: SwiftPM needs a Package.swift for {}",
                            plugin.name,
                            platform.name()
                        );
                    }
                    if let Some(path) = config["entry"].as_str() {
                        let source = std::fs::read_to_string(dir.join(path))?;
                        if config["backend"] == "kotlin" {
                            let namespace =
                                config["namespace"].as_str().context("missing namespace")?;
                            let actual = source
                                .lines()
                                .find_map(|line| line.trim().strip_prefix("package "))
                                .unwrap_or("")
                                .split_whitespace()
                                .next()
                                .unwrap_or("")
                                .trim_end_matches(';')
                                .replace('\u{60}', "");
                            ensure!(
                                actual == namespace,
                                "{}: {path} must declare package {namespace}",
                                plugin.name
                            );
                        }
                        if matches!(
                            config["backend"].as_str(),
                            Some("kotlin" | "arkts" | "typescript")
                        ) {
                            let node = self
                                .nodes
                                .get(sdk["id"].as_str().context("missing SDK id")?)
                                .context("missing SDK node")?;
                            ensure!(
                                node["features"]
                                    .as_array()
                                    .is_some_and(|features| features.iter().any(|f| f == "host")),
                                "{}: enable the host feature on maui_plugin for {}",
                                plugin.name,
                                platform.name()
                            );
                        }
                    }
                }
            }
            if let Some(api) = public["metadata"]["maui"]["plugin"]["api-package"].as_str()
                && let Some(package) = self.dependency(&plugin.id, api)?
                && let Some(sdk) = self.dependency(
                    package["id"].as_str().context("missing API package id")?,
                    "maui_plugin",
                )?
            {
                bind(package, sdk)?;
            }
        }
        Ok(())
    }

    fn check_api(&self, public: &Plugin, provider: &str) -> Result<()> {
        if let Some(api) =
            self.packages[public.id.as_str()]["metadata"]["maui"]["plugin"].get("api-package")
        {
            let api = api.as_str().context("api-package must be a package name")?;
            let expected = self
                .dependency(&public.id, api)?
                .with_context(|| format!("{} must depend on {api}", public.name))?;
            ensure!(
                self.dependency(provider, api)?
                    .is_some_and(|dep| dep["id"] == expected["id"]),
                "{} and {} must depend on the same {api} crate",
                public.name,
                self.packages[provider]["name"]
            );
        }
        Ok(())
    }

    pub(super) fn resolve(&self, plugin: &mut Plugin, target: Option<Platform>) -> Result<()> {
        let public = self.packages[plugin.id.as_str()];
        for name in plugin.platforms.keys().cloned().collect::<Vec<_>>() {
            let platform = Platform::parse(&name)?;
            if target.is_some_and(|t| t != platform) {
                continue;
            }
            let Some(package) = plugin.platforms[&name]["default-package"].as_str() else {
                continue;
            };
            let Some(child) = self.dependency(&plugin.id, package)? else {
                // Optional default features may have been turned off by the app.
                ensure!(
                    public["dependencies"]
                        .as_array()
                        .context("missing dependencies")?
                        .iter()
                        .any(|d| d["kind"].is_null()
                            && d["name"] == package
                            && d["optional"] == true),
                    "missing direct dependency {package} for {name}"
                );
                plugin.platforms.get_mut(&name).unwrap()["enabled"] = json!(false);
                continue;
            };
            let mut provider = Plugin::parse(child, package)?
                .with_context(|| format!("{package} has no MAUI plugin declaration"))?;
            ensure!(
                provider.interface == plugin.interface,
                "{package} must implement {}",
                plugin.interface
            );
            let mut config = provider
                .platforms
                .remove(&name)
                .with_context(|| format!("{package} does not support {name}"))?;
            ensure!(
                config.get("default-package").is_none(),
                "nested default-package in {package}"
            );
            plugin.conditional_runtime |= provider.conditional_runtime;
            self.check_api(plugin, &provider.id)?;
            config["default-package"] = json!(package);
            plugin.providers.insert(platform, provider.manifest);
            plugin.platforms.insert(name, config);
        }
        Ok(())
    }

    // A single direct implementation takes precedence over a federated default.
    // An explicit alias can disambiguate two direct implementations.
    pub(super) fn select(
        &self,
        plugins: &mut [Plugin],
        platform: Platform,
        overrides: &Value,
        devices: Option<&[String]>,
    ) -> Result<()> {
        let mut choices = BTreeMap::new();
        if let Some(table) = overrides.get(platform.name()) {
            for (interface, alias) in table
                .as_object()
                .context("platform overrides must be a table")?
            {
                let alias = alias
                    .as_str()
                    .context("override must be a Cargo dependency name")?
                    .replace('-', "_");
                choices.insert(interface.as_str(), alias);
            }
        }
        let mut groups = BTreeMap::<String, Vec<usize>>::new();
        for (i, plugin) in plugins.iter().enumerate() {
            if !matches!(
                plugin.status(platform, None)?,
                Support::Disabled | Support::Unsupported
            ) {
                groups.entry(plugin.interface.clone()).or_default().push(i);
            }
        }
        for (interface, indices) in groups {
            let preferred = choices
                .remove(interface.as_str())
                .map(|alias| {
                    indices
                        .iter()
                        .copied()
                        .find(|&i| plugins[i].alias == alias)
                        .with_context(|| {
                            format!(
                                "{alias} is not an enabled implementation of {interface} on {}",
                                platform.name()
                            )
                        })
                })
                .transpose()?;
            let choose = |eligible: &[usize]| -> Result<usize> {
                let selected = if let Some(i) = preferred.filter(|i| eligible.contains(i)) {
                    i
                } else {
                    let explicit: Vec<_> = eligible
                        .iter()
                        .copied()
                        .filter(|&i| !plugins[i].providers.contains_key(&platform))
                        .collect();
                    let candidates = if explicit.is_empty() {
                        eligible
                    } else {
                        &explicit
                    };
                    ensure!(
                        candidates.len() == 1,
                        "multiple implementations of {interface} for {}. Select a dependency in [package.metadata.maui.overrides.{}]",
                        platform.name(),
                        platform.name()
                    );
                    candidates[0]
                };
                for public in plugins
                    .iter()
                    .filter(|p| p.interface == interface && p.id != plugins[selected].id)
                {
                    self.check_api(public, &plugins[selected].id)?;
                }
                Ok(selected)
            };
            if let Some(devices) = devices {
                // A phone-specific implementation can replace a generic provider
                // on phones while the same HAP uses its default elsewhere.
                let mut active = BTreeMap::<usize, Vec<&str>>::new();
                for name in devices {
                    let eligible = indices
                        .iter()
                        .copied()
                        .filter(|&i| plugins[i].platforms["ohos"]["devices"].get(name).is_some())
                        .collect::<Vec<_>>();
                    if !eligible.is_empty() {
                        active.entry(choose(&eligible)?).or_default().push(name);
                    }
                }
                for i in indices {
                    super::ohos::select(
                        &mut plugins[i],
                        devices,
                        active.get(&i).map_or(&[], Vec::as_slice),
                    )?;
                }
            } else {
                let selected = choose(&indices)?;
                for i in indices {
                    plugins[i].overridden = i != selected;
                }
            }
        }
        ensure!(
            choices.is_empty(),
            "no enabled plugin matches overrides for {}: {choices:?}",
            platform.name()
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equal_sdk_versions_from_different_sources_have_distinct_types() -> Result<()> {
        let registry = "registry+https://example.org#maui_plugin@0.9.1";
        let checkout = "path+file:///sdk#maui_plugin@0.9.1";
        let mut metadata = json!({
            "packages": [
                {"id":"app","name":"demo"},
                {"id":"framework","name":"maui"},
                {"id":registry,"name":"maui_plugin","version":"0.9.1"},
                {"id":checkout,"name":"maui_plugin","version":"0.9.1"}
            ],
            "resolve":{"nodes":[
                {"id":"app","deps":[
                    {"pkg":"framework","dep_kinds":[{"kind":null}]},
                    {"pkg":checkout,"dep_kinds":[{"kind":"build"}]}
                ]},
                {"id":"framework","deps":[{"pkg":registry,"dep_kinds":[{"kind":null}]}]}
            ]}
        });
        Graph::new(&metadata)?.check_sdks("app", &[], Platform::Web, &Mode::Build)?;
        metadata["resolve"]["nodes"][0]["deps"][1]["dep_kinds"][0]["kind"] = Value::Null;
        let error = Graph::new(&metadata)?
            .check_sdks("app", &[], Platform::Web, &Mode::Build)
            .unwrap_err()
            .to_string();
        assert!(
            error.contains(registry) && error.contains(checkout),
            "{error}"
        );
        Ok(())
    }
}
