//! Keep version changes local to a plugin workspace. Cargo owns packaging,
//! registry authentication and the order in which packages are uploaded.
use anyhow::{Context, Result, ensure};
use clap::Args;
use semver::Version;
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
};
use toml_edit::{DocumentMut, Item, value};

#[derive(Deserialize)]
struct Workspace {
    workspace_root: PathBuf,
    packages: Vec<Package>,
}

#[derive(Deserialize)]
struct Package {
    name: String,
    version: Version,
    manifest_path: PathBuf,
    publish: Option<Vec<String>>,
    metadata: serde_json::Value,
    dependencies: Vec<Dependency>,
}

#[derive(Deserialize)]
struct Dependency {
    path: Option<PathBuf>,
    kind: Option<String>,
}

impl Workspace {
    #[expect(
        clippy::disallowed_methods,
        reason = "CLI queries Cargo before packaging"
    )]
    fn load() -> Result<Self> {
        let out = Command::new("cargo")
            .args(["metadata", "--format-version=1", "--no-deps"])
            .output()?;
        ensure!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let metadata: serde_json::Value = serde_json::from_slice(&out.stdout)?;
        for package in metadata["packages"]
            .as_array()
            .context("missing workspace members")?
        {
            maui_build::validate_plugin_package(package)?;
        }
        let workspace: Self = serde_json::from_value(metadata)?;
        // Cargo paths on Windows can lack the verbatim prefix returned by canonicalize.
        ensure!(
            workspace.workspace_root.canonicalize()? == env::current_dir()?.canonicalize()?,
            "run in the root of the plugin workspace"
        );
        Ok(workspace)
    }

    // Only include the public crate and its normal/build dependencies, including
    // target-specific and optional packages. Never publish unrelated members.
    fn plan(&self) -> Result<Vec<&Package>> {
        let packages = self
            .packages
            .iter()
            .map(|p| (p.manifest_path.parent().unwrap(), p))
            .collect::<BTreeMap<_, _>>();
        let root = packages
            .get(self.workspace_root.as_path())
            .context("expected a plugin package at the workspace root")?;
        ensure!(
            root.metadata["maui"]["plugin"].is_object(),
            "expected a MAUI plugin"
        );
        let mut ordered = Vec::new();
        let mut visiting = BTreeSet::new();
        fn visit<'a>(
            package: &'a Package,
            packages: &BTreeMap<&Path, &'a Package>,
            visiting: &mut BTreeSet<&'a Path>,
            ordered: &mut Vec<&'a Package>,
        ) -> Result<()> {
            if ordered
                .iter()
                .any(|p| p.manifest_path == package.manifest_path)
            {
                return Ok(());
            }
            ensure!(
                visiting.insert(&package.manifest_path),
                "cyclic plugin dependencies at {}",
                package.name
            );
            for dep in &package.dependencies {
                if dep.kind.as_deref() != Some("dev")
                    && let Some(path) = dep.path.as_deref()
                    && let Some(child) = packages.get(path)
                {
                    visit(child, packages, visiting, ordered)?;
                }
            }
            visiting.remove(package.manifest_path.as_path());
            ordered.push(package);
            Ok(())
        }
        visit(root, &packages, &mut visiting, &mut ordered)?;
        ensure!(
            ordered.len() == packages.len(),
            "workspace includes unrelated packages. Select packages explicitly with Cargo"
        );
        Ok(ordered)
    }
}

fn replace_version(item: &mut Item, new: String) -> Result<()> {
    let old = item
        .as_value()
        .filter(|v| v.is_str())
        .context("expected a version string")?
        .decor()
        .clone();
    *item = value(new);
    *item.as_value_mut().unwrap().decor_mut() = old;
    Ok(())
}

pub(super) fn version(version: &Version) -> Result<()> {
    let workspace = Workspace::load()?;
    let packages = workspace.plan()?;
    let path = workspace.workspace_root.join("Cargo.toml");
    ensure!(!path.is_symlink(), "expected a regular Cargo.toml");
    let mut doc = fs::read_to_string(&path)?.parse::<DocumentMut>()?;
    let shared = doc["package"]["version"]
        .get("workspace")
        .and_then(Item::as_bool)
        == Some(true);
    if shared {
        let table = &mut doc["workspace"];
        replace_version(&mut table["package"]["version"], version.to_string())?;
        for package in packages.iter().take(packages.len() - 1) {
            let member = fs::read_to_string(&package.manifest_path)?.parse::<DocumentMut>()?;
            ensure!(
                member["package"]["version"]
                    .get("workspace")
                    .and_then(Item::as_bool)
                    == Some(true),
                "{} must inherit workspace.package.version",
                package.name
            );
            let dep = table
                .get_mut("dependencies")
                .and_then(|deps| deps.get_mut(&package.name))
                .with_context(|| format!("expected {} in workspace.dependencies", package.name))?;
            let dir = dep
                .get("path")
                .and_then(Item::as_str)
                .context("expected a local package path")?;
            ensure!(
                workspace
                    .workspace_root
                    .join(dir)
                    .join("Cargo.toml")
                    .canonicalize()?
                    == package.manifest_path.canonicalize()?,
                "unexpected path for {}",
                package.name
            );
            replace_version(
                dep.get_mut("version")
                    .context("expected a versioned workspace dependency")?,
                format!(">={version}"),
            )?;
        }
    } else {
        ensure!(
            packages.len() == 1,
            "multi-package plugins must inherit workspace.package.version"
        );
        replace_version(&mut doc["package"]["version"], version.to_string())?;
    }
    let mut tmp = tempfile::NamedTempFile::new_in(&workspace.workspace_root)?;
    tmp.as_file()
        .set_permissions(fs::metadata(&path)?.permissions())?;
    tmp.write_all(doc.to_string().as_bytes())?;
    tmp.persist(path)?;
    println!("Set {} package(s) to {version}", packages.len());
    Ok(())
}

#[derive(Args)]
pub(super) struct Publish {
    /// List the local packages and versions without contacting a registry.
    #[arg(long, group = "mode")]
    plan: bool,
    /// Run Cargo's package checks without uploading (default).
    #[arg(long, group = "mode")]
    dry_run: bool,
    /// Publish the packages to the registry.
    #[arg(long, group = "mode")]
    execute: bool,
    /// Use this Cargo registry.
    #[arg(long)]
    registry: Option<String>,
}

/// Validate the exact selection Cargo will package, including files omitted
/// by .gitignore, include/exclude or a nested Cargo workspace.
#[expect(
    clippy::disallowed_methods,
    reason = "Cargo computes its own package file list"
)]
fn check_archive(package: &Package) -> Result<()> {
    let root = package
        .manifest_path
        .parent()
        .context("missing crate root")?;
    let listing = Command::new("cargo")
        .args(["package", "--list", "--manifest-path"])
        .arg(&package.manifest_path)
        .output()?;
    ensure!(
        listing.status.success(),
        "{}",
        String::from_utf8_lossy(&listing.stderr)
    );
    let names = std::str::from_utf8(&listing.stdout)?
        .lines()
        .map(|s| s.replace('\\', "/"))
        .collect::<BTreeSet<_>>();
    let mut expected = Vec::new();
    fn sources(root: &Path, dir: &Path, expected: &mut Vec<String>, resources: bool) -> Result<()> {
        for item in fs::read_dir(dir)? {
            let item = item?;
            let path = item.path();
            let name = item.file_name();
            let name = name.to_str().context("non-UTF-8 adapter path")?;
            // Names such as "build" or "tests" can occur in real asset paths.
            // The host copies those directories verbatim once inside resources.
            if name.starts_with('.')
                || (!resources
                    && matches!(
                        name,
                        "target" | "node_modules" | "dist" | "build" | "oh_modules"
                    ))
                || (!resources && root == dir && matches!(name, "example" | "tests"))
            {
                continue;
            }
            let include = resources
                || matches!(
                    name,
                    "res"
                        | "resources"
                        | "Resources"
                        | "assets"
                        | "Sources"
                        | "jniLibs"
                        | "rawfile"
                );
            if item.file_type()?.is_dir() {
                if !include && path.join("Cargo.toml").is_file() {
                    continue;
                }
                sources(root, &path, expected, include)?;
            } else if include
                || name == "AndroidManifest.xml"
                || name == "oh-package.json5"
                || matches!(
                    path.extension().and_then(|s| s.to_str()),
                    Some(
                        "kt" | "java"
                            | "ets"
                            | "ts"
                            | "swift"
                            | "js"
                            | "mjs"
                            | "h"
                            | "c"
                            | "cpp"
                            | "rs"
                            | "so"
                            | "har"
                    )
                )
            {
                expected.push(
                    path.strip_prefix(root)?
                        .to_str()
                        .context("invalid source path")?
                        .replace('\\', "/"),
                );
            }
        }
        Ok(())
    }
    if let Some(plugin) = package.metadata["maui"]["plugin"].as_object() {
        // A custom entry may live outside platforms/. The host includes sibling
        // sources and resources from the entry's directory too.
        let mut roots = BTreeSet::new();
        if plugin.contains_key("implements") {
            roots.insert(root.to_owned());
        } else if root.join("platforms").is_dir() {
            roots.insert(root.join("platforms"));
        }
        for entry in plugin
            .values()
            .filter_map(|config| config["entry"].as_str())
        {
            let path = root.join(entry);
            expected.push(
                path.strip_prefix(root)?
                    .to_string_lossy()
                    .replace('\\', "/"),
            );
            roots.insert(
                path.parent()
                    .context("missing adapter directory")?
                    .to_owned(),
            );
        }
        for dir in &roots {
            if !dir.ancestors().skip(1).any(|p| roots.contains(p)) {
                sources(root, dir, &mut expected, false)?;
            }
        }
        if root.join("build.rs").is_file() {
            expected.push("build.rs".into())
        }
    }
    expected.retain(|name| !names.contains(name));
    expected.sort();
    expected.dedup();
    ensure!(
        expected.is_empty(),
        "{} archive omits plugin files: {}. Check Cargo include/exclude and ignored files.",
        package.name,
        expected.join(", ")
    );
    Ok(())
}

impl Publish {
    pub(super) fn run(self) -> Result<ExitCode> {
        let workspace = Workspace::load()?;
        let packages = workspace.plan()?;
        let mut blocked = false;
        for package in &packages {
            let status = if package.publish.as_ref().is_some_and(Vec::is_empty) {
                blocked = true;
                " (publish = false)"
            } else {
                ""
            };
            println!("{} {}{status}", package.name, package.version);
        }
        if self.plan {
            return Ok(ExitCode::SUCCESS);
        }
        ensure!(
            !blocked,
            "publish = false in plugin workspace. Check package metadata before enabling publication"
        );
        for package in packages {
            check_archive(package)?;
        }
        let mut cmd = Command::new("cargo");
        cmd.args(["publish", "--workspace"]);
        if !self.execute {
            cmd.arg("--dry-run");
        }
        if let Some(registry) = self.registry {
            cmd.arg("--registry").arg(registry);
        }
        super::run_command(&mut cmd)
    }
}
