//! Stage binary resources without rewriting a plugin or an application's source tree.
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

#[derive(Default)]
pub(super) struct Resources {
    files: BTreeMap<String, Vec<PathBuf>>,
    android: Vec<String>,
    ohpm: BTreeMap<String, String>,
}
impl Resources {
    fn add(&mut self, source: &Path, dest: String) -> Result<()> {
        ensure!(
            !source.is_symlink(),
            "symlink in plugin resources: {}",
            source.display()
        );
        if source.is_dir() {
            for item in fs::read_dir(source)? {
                let item = item?;
                let file = item.file_name();
                let file = file.to_str().context("invalid resource filename")?;
                if !file.starts_with('.') {
                    self.add(&item.path(), format!("{dest}/{file}"))?;
                }
            }
        } else {
            ensure!(
                source.is_file(),
                "expected plugin resource: {}",
                source.display()
            );
            let files = self.files.entry(dest.clone()).or_default();
            ensure!(
                files.is_empty() || element_file(&dest),
                "conflicting plugin resource {dest}"
            );
            files.push(source.to_owned());
        }
        Ok(())
    }
    pub(super) fn android(
        &mut self,
        root: &Path,
        name: &str,
        namespace: &str,
        minimum: Option<&str>,
        files: &mut BTreeMap<String, String>,
    ) -> Result<()> {
        let module = format!("maui_{name}");
        let prefix = format!("android/{module}");
        let mut any = false;
        for entry in ["AndroidManifest.xml", "res", "assets", "jniLibs"] {
            let source = root.join(entry);
            if source.try_exists()? {
                self.add(&source, format!("{prefix}/src/main/{entry}"))?;
                any = true;
            }
        }
        if !any {
            return Ok(());
        }
        if !root.join("AndroidManifest.xml").is_file() {
            files.insert(
                format!("{prefix}/src/main/AndroidManifest.xml"),
                "<manifest />\n".into(),
            );
        }
        let min = minimum.unwrap_or("21").parse::<u32>()?;
        ensure!(
            namespace
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._".contains(&b)),
            "invalid Android namespace"
        );
        let script = format!(
            r#"plugins {{ id("com.android.library") }}
android {{
    namespace = "{namespace}"
    compileSdk = 36
    defaultConfig {{ minSdk = {min} }}
}}
"#
        );
        ensure!(
            files
                .insert(format!("{prefix}/build.gradle.kts"), script)
                .is_none(),
            "duplicate Android plugin {name}"
        );
        self.android.push(module);
        Ok(())
    }
    pub(super) fn gradle(&self) -> (String, String, String) {
        let (mut settings, mut attach, mut deps) = (String::new(), String::new(), String::new());
        if !self.android.is_empty() {
            settings.push_str("gradle.settingsEvaluated { settings ->\n  def root = settings.providers.gradleProperty('mauiPluginRoot').get()\n");
            for module in &self.android {
                settings.push_str(&format!("  settings.include(':{module}')\n  settings.project(':{module}').projectDir = new File(root, 'android/{module}')\n"));
                attach.push_str(&format!(
                    "    project.dependencies.add('implementation', project.project(':{module}'))\n"
                ));
                deps.push_str(&format!("    implementation(project(\":{module}\"))\n"));
            }
            settings.push_str("}\n");
        }
        (settings, attach, deps)
    }

    pub(super) fn harmony(&mut self, root: &Path, name: &str) -> Result<()> {
        let resources = root.join("resources");
        if resources.try_exists()? {
            self.add(&resources, "resources".into())?;
        }
        let package = root.join("oh-package.json5");
        if !package.try_exists()? {
            return Ok(());
        }
        let manifest: Value = json5::from_str(&fs::read_to_string(&package)?)
            .with_context(|| package.display().to_string())?;
        let Some(deps) = manifest.get("dependencies") else {
            return Ok(());
        };
        for (package, spec) in deps
            .as_object()
            .context("OHPM dependencies must be an object")?
        {
            let value = spec
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .context("expected an OHPM dependency version")?;
            let version = if let Some(relative) = value.strip_prefix("file:") {
                let path = Path::new(relative);
                ensure!(
                    path.extension().is_some_and(|s| s == "har")
                        && root
                            .join(path)
                            .canonicalize()?
                            .starts_with(root.canonicalize()?),
                    "expected an in-package .har file for {package}"
                );
                let filename = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .context("invalid HAR filename")?;
                let dest = format!("libs/{name}/{filename}");
                self.add(&root.join(path), dest.clone())?;
                format!("file:./{dest}")
            } else {
                value.to_owned()
            };
            if let Some(previous) = self.ohpm.insert(package.clone(), version.clone()) {
                ensure!(
                    previous == version,
                    "conflicting OHPM dependency {package}: {previous} and {version}"
                );
            }
        }
        Ok(())
    }
    pub(super) fn write(&self, dir: &Path) -> Result<()> {
        for (relative, sources) in &self.files {
            let target = dir.join(relative);
            let exists = target.try_exists()?;
            ensure!(
                !exists || element_file(relative),
                "conflicting host resource {relative}"
            );
            fs::create_dir_all(target.parent().context("missing resource parent")?)?;
            if exists || sources.len() > 1 {
                merge_elements(&target, sources, exists)?;
            } else {
                fs::copy(&sources[0], target)?;
            }
        }
        if !self.ohpm.is_empty() {
            fs::write(
                dir.join("oh-package.json5"),
                serde_json::to_vec_pretty(&json!({"dependencies":self.ohpm}))?,
            )?;
        }
        Ok(())
    }
}

// Only HarmonyOS element collections have name-based merge semantics.
// Never reinterpret media, raw files, Android resources or project profiles.
fn element_file(relative: &str) -> bool {
    let relative = relative.strip_prefix("src/main/").unwrap_or(relative);
    let mut parts = relative.split('/');
    matches!((parts.next(),parts.next(),parts.next(),parts.next(),parts.next()),
        (Some("resources"), Some(qualifier), Some("element"),Some(file),None)
        if qualifier!="rawfile" && qualifier!="resfile" && file.ends_with(".json"))
}

fn merge_elements(target: &Path, sources: &[PathBuf], exists: bool) -> Result<()> {
    let mut elements: BTreeMap<String, BTreeMap<String, Value>> = BTreeMap::new();
    for path in exists
        .then_some(target)
        .into_iter()
        .chain(sources.iter().map(PathBuf::as_path))
    {
        let groups: BTreeMap<String, Vec<Value>> = serde_json::from_slice(&fs::read(path)?)
            .with_context(|| format!("invalid HarmonyOS resource {}", path.display()))?;
        for (kind, items) in groups {
            let group = elements.entry(kind.clone()).or_default();
            for item in items {
                let name = item["name"]
                    .as_str()
                    .with_context(|| format!("missing {kind} name in {}", path.display()))?;
                if let Some(previous) = group.get(name) {
                    ensure!(
                        *previous == item,
                        "conflicting HarmonyOS {kind} resource {name} in {} and {}",
                        target.display(),
                        path.display()
                    );
                } else {
                    group.insert(name.to_owned(), item);
                }
            }
        }
    }
    let merged = elements
        .into_iter()
        .map(|(kind, values)| (kind, values.into_values().collect::<Vec<_>>()))
        .collect::<BTreeMap<_, _>>();
    fs::write(target, serde_json::to_vec_pretty(&merged)?)?;
    Ok(())
}

/// Only the staged entry module is modified. The host always owns its metadata.
pub(crate) fn install_harmony(entry: &Path, plugins: &Path) -> Result<()> {
    let path = plugins.join("oh-package.json5");
    if path.try_exists()? {
        let package = entry.join("oh-package.json5");
        let mut manifest: Value = json5::from_str(&fs::read_to_string(&package)?)?;
        let deps: Value = serde_json::from_slice(&fs::read(&path)?)?;
        for (name, spec) in deps["dependencies"]
            .as_object()
            .context("invalid plugin dependencies")?
        {
            let existing = &manifest["dependencies"][name];
            ensure!(
                existing.is_null() || existing == spec,
                "conflicting OHPM dependency {name}: {existing} and {spec}"
            );
            manifest["dependencies"][name] = spec.clone();
        }
        fs::write(package, serde_json::to_vec_pretty(&manifest)?)?;
        fs::remove_file(path)?;
    }
    for (src, dst) in [("resources", "src/main/resources"), ("libs", "libs")] {
        let source = plugins.join(src);
        if source.is_dir() {
            let mut copy = Resources::default();
            copy.add(&source, dst.into())?;
            copy.write(entry)?;
            fs::remove_dir_all(source)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn android_resources_have_an_independent_namespace_and_binary_source_set() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        fs::create_dir_all(root.join("jniLibs/x86_64"))?;
        fs::write(root.join("jniLibs/x86_64/libdemo.so"), [0, 255, 17])?;
        fs::write(root.join("AndroidManifest.xml"), "<manifest />")?;
        let mut staged = Resources::default();
        let mut files = BTreeMap::new();
        staged.android(root, "sample", "org.demo.sample", Some("26"), &mut files)?;
        let module = "android/maui_sample";
        assert!(files["android/maui_sample/build.gradle.kts"].contains("org.demo.sample"));
        let (settings, init, dependencies) = staged.gradle();
        assert!(
            settings.contains(module)
                && init.contains(":maui_sample")
                && dependencies.contains(":maui_sample")
        );
        let out = root.join("generated");
        staged.write(&out)?;
        let main = out.join(module).join("src/main");
        assert_eq!(
            fs::read(main.join("jniLibs/x86_64/libdemo.so"))?,
            [0, 255, 17]
        );
        assert_eq!(
            fs::read_to_string(main.join("AndroidManifest.xml"))?,
            "<manifest />"
        );
        Ok(())
    }
    #[test]
    fn harmony_element_files_merge_by_name_and_reject_conflicting_values() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let element = "resources/base/element/color.json";
        let color = |dir: &str, name: &str, value: &str| -> Result<()> {
            let path = root.join(dir).join(element);
            fs::create_dir_all(path.parent().unwrap())?;
            fs::write(
                path,
                serde_json::to_vec(&json!({"color":[{"name":name,"value":value}]}))?,
            )?;
            Ok(())
        };
        color("entry/src/main", "background", "#000000")?;
        color("first", "accent", "#001122")?;
        color("second", "title", "#112233")?;
        let mut resources = Resources::default();
        for name in ["first", "second"] {
            resources.harmony(&root.join(name), name)?;
        }
        let plugins = root.join("plugins");
        resources.write(&plugins)?;
        let entry = root.join("entry");
        install_harmony(&entry, &plugins)?;
        let result = entry.join("src/main").join(element);
        let bytes = fs::read(&result)?;
        let data: Value = serde_json::from_slice(&bytes)?;
        let colors = data["color"].as_array().unwrap();
        assert_eq!(colors.len(), 3);
        assert!(colors.iter().any(|v| v["name"] == "background"));
        color("conflict", "accent", "#ffffff")?;
        let mut conflict = Resources::default();
        conflict.harmony(&root.join("conflict"), "conflict")?;
        conflict.write(&plugins)?;
        let err = install_harmony(&entry, &plugins).unwrap_err();
        assert!(err.to_string().contains("accent"), "{err}");
        assert_eq!(fs::read(result)?, bytes);
        Ok(())
    }

    #[test]
    fn harmony_resources_and_dependencies_merge_only_without_conflicts() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let entry = root.join("entry");
        let plugins = entry.join("src/main/ets/maui/plugins");
        fs::create_dir_all(&plugins)?;
        fs::create_dir_all(root.join("resources/rawfile"))?;
        fs::write(root.join("resources/rawfile/data.bin"), [255, 0])?;
        fs::write(root.join("lib.har"), [0, 255])?;
        fs::write(
            root.join("oh-package.json5"),
            "{dependencies: {remote:'1.2.3',local:'file:./lib.har'}}",
        )?;
        let mut staged = Resources::default();
        staged.harmony(root, "sample")?;
        staged.write(&plugins)?;
        let package = entry.join("oh-package.json5");
        fs::write(&package, "{dependencies: {remote:'2.0.0'}}")?;
        assert!(install_harmony(&entry, &plugins).is_err());
        fs::write(&package, "{dependencies: {existing:'1.0.0'}}")?;
        install_harmony(&entry, &plugins)?;
        let manifest: Value = serde_json::from_slice(&fs::read(package)?)?;
        assert_eq!(
            manifest["dependencies"],
            json!({"existing":"1.0.0","remote":"1.2.3","local":"file:./libs/sample/lib.har"})
        );
        assert_eq!(fs::read(entry.join("libs/sample/lib.har"))?, [0, 255]);
        assert_eq!(
            fs::read(entry.join("src/main/resources/rawfile/data.bin"))?,
            [255, 0]
        );
        assert!(!plugins.join("resources").exists());
        Ok(())
    }
}
