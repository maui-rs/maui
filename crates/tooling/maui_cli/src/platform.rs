//! Add the same platform files as new without replacing application code.
use super::{PackageName, Platform};
use anyhow::{Context, Result, ensure};
use clap::{Subcommand, ValueEnum};
use std::{
    collections::BTreeSet,
    env, fs,
    io::Write,
    path::{Path, PathBuf},
};
use toml_edit::DocumentMut;

#[derive(Subcommand)]
pub(super) enum Action {
    /// Add platforms or restore missing files. Existing files are kept.
    Init {
        #[arg(required = true, value_delimiter = ',')]
        platforms: Vec<Platform>,
        /// Show the files that would be created or kept.
        #[arg(long)]
        dry_run: bool,
    },
    /// Check plugin requirements without compiling or installing a toolchain.
    Check {
        platform: Platform,
        /// Check the HarmonyOS smartwatch package.
        #[arg(long)]
        wearable: bool,
        #[arg(long, value_delimiter = ',')]
        features: Vec<String>,
    },
}

impl Action {
    pub(super) fn execute(self) -> Result<()> {
        match self {
            Self::Init { platforms, dry_run } => init(&platforms, dry_run),
            Self::Check {
                platform,
                features,
                wearable,
            } => {
                maui_build::check_platform(platform, &features, wearable)?;
                println!("Checked {} plugin requirements.", platform.name());
                Ok(())
            }
        }
    }
}

// Preflight every ancestor before creating anything. A dangling link is not a missing file.
fn plan(src: &Path, root: &Path, rel: &Path, files: &mut Vec<PathBuf>) -> Result<()> {
    let target = root.join(rel);
    ensure!(
        !target.is_symlink(),
        "refusing symlink {}",
        target.display()
    );
    if src.is_dir() {
        ensure!(
            !target.try_exists()? || target.is_dir(),
            "expected a directory at {}",
            target.display()
        );
        for item in fs::read_dir(src)? {
            let item = item?;
            plan(&item.path(), root, &rel.join(item.file_name()), files)?;
        }
    } else if target.try_exists()? {
        ensure!(target.is_file(), "expected a file at {}", target.display());
        println!("keep {}", rel.display());
    } else {
        files.push(rel.to_owned());
    }
    Ok(())
}

fn init(platforms: &[Platform], dry_run: bool) -> Result<()> {
    let root = env::current_dir()?;
    let cargo = root.join("Cargo.toml");
    ensure!(!cargo.is_symlink(), "refusing symlink Cargo.toml");
    let original = fs::read_to_string(&cargo).context("run in a MAUI application directory")?;
    let mut doc = original.parse::<DocumentMut>()?;
    let package = doc
        .get("package")
        .context("expected an application package")?;
    let name = PackageName::parse(
        package
            .get("name")
            .and_then(|s| s.as_str())
            .context("missing package name")?
            .to_owned(),
    )?;
    let settings = package
        .get("metadata")
        .and_then(|t| t.get("maui"))
        .filter(|m| {
            m.get("plugin").is_none()
                && (m.get("platforms").is_some()
                    || doc.get("bin").is_some()
                    || root.join("src/main.rs").is_file())
        })
        .context("expected a MAUI application")?;
    let existing = settings
        .get("platforms")
        .map(|s| s.as_array().context("expected platforms array"))
        .transpose()?;
    let mut selected = BTreeSet::new();
    if let Some(array) = existing {
        for entry in array {
            let platform =
                Platform::from_str(entry.as_str().context("expected a platform name")?, false)
                    .map_err(anyhow::Error::msg)?;
            ensure!(
                selected.insert(platform),
                "duplicate platform {}",
                platform.name()
            );
        }
    }
    ensure!(
        platforms.iter().collect::<BTreeSet<_>>().len() == platforms.len(),
        "repeated platform"
    );
    let version = package
        .get("version")
        .and_then(|v| v.as_str())
        .unwrap_or(maui_build::DEFAULT_PROJECT_VERSION);
    let temp = tempfile::tempdir()?;
    let org = settings
        .get("org")
        .map(|v| {
            v.as_str()
                .context("org must be a string")?
                .parse::<maui_build::Organization>()
        })
        .transpose()?
        .unwrap_or_default();
    maui_build::scaffold(temp.path(), &name.0, version, &org, platforms)?;
    let mut files = Vec::new();
    plan(
        &temp.path().join("platforms"),
        &root,
        Path::new("platforms"),
        &mut files,
    )?;
    let add_icon = selected.len() == 1
        && selected.contains(&Platform::MpWechat)
        && settings.get("icon").is_none();
    if platforms.iter().any(|p| *p != Platform::MpWechat)
        && (add_icon || settings.get("icon").and_then(|s| s.as_str()) == Some("assets/icon.png"))
    {
        plan(
            &temp.path().join("assets"),
            &root,
            Path::new("assets"),
            &mut files,
        )?;
        if add_icon {
            doc["package"]["metadata"]["maui"]["icon"] = toml_edit::value("assets/icon.png");
        }
    }
    if let Some(array) = doc["package"]["metadata"]["maui"]
        .get_mut("platforms")
        .and_then(|s| s.as_array_mut())
    {
        for platform in platforms {
            if selected.insert(*platform) {
                array.push(platform.name());
            }
        }
    }
    let updated = doc.to_string();
    files.sort();
    for rel in &files {
        println!("create {}", rel.display());
    }
    if updated != original {
        println!("update Cargo.toml");
    }
    if dry_run {
        return Ok(());
    }
    for rel in files {
        let target = root.join(&rel);
        let parent = target.parent().context("missing parent")?;
        fs::create_dir_all(parent)?;
        let mut out = tempfile::NamedTempFile::new_in(parent)?;
        let source = temp.path().join(rel);
        std::io::copy(&mut fs::File::open(&source)?, out.as_file_mut())?;
        out.as_file()
            .set_permissions(fs::metadata(source)?.permissions())?;
        out.persist_noclobber(&target)
            .with_context(|| format!("creating {}", target.display()))?;
    }
    if updated != original {
        let mut out = tempfile::NamedTempFile::new_in(&root)?;
        out.write_all(updated.as_bytes())?;
        out.as_file()
            .set_permissions(fs::metadata(&cargo)?.permissions())?;
        ensure!(
            fs::read_to_string(&cargo)? == original,
            "Cargo.toml changed while adding platforms, rerun init"
        );
        out.persist(cargo)?;
    }
    Ok(())
}
