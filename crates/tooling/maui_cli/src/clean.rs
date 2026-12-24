use super::run_command;
use anyhow::{Context, Result, ensure};
use clap::{Args, ValueEnum};
use maui_build::Platform;
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
};

#[derive(Args)]
pub(super) struct Clean {
    /// Limit cleanup to a platform's generated directories and skip cargo clean.
    #[arg(value_enum)]
    platform: Option<Platform>,
    /// Print the planned removals without deleting files.
    #[arg(long)]
    dry_run: bool,
    /// Path to the project Cargo.toml.
    #[arg(long, value_name = "PATH")]
    manifest_path: Option<PathBuf>,
}

impl Clean {
    pub(super) fn execute(self) -> Result<ExitCode> {
        let manifest = self
            .manifest_path
            .as_deref()
            .unwrap_or(Path::new("Cargo.toml"))
            .canonicalize()
            .context("run in a Cargo project or supply --manifest-path")?;
        ensure!(
            manifest.is_file() && manifest.ends_with("Cargo.toml"),
            "expected Cargo.toml"
        );
        let root = manifest
            .parent()
            .context("missing project directory")?
            .join("build");
        if self.platform.is_none() {
            let mut command = Command::new("cargo");
            command.arg("clean").arg("--manifest-path").arg(manifest);
            if self.dry_run {
                command.arg("--dry-run");
            }
            let code = run_command(&mut command)?;
            if code != ExitCode::SUCCESS {
                return Ok(code);
            }
        }
        if root.is_dir() && !root.is_symlink() {
            for platform in Platform::value_variants() {
                if self.platform.is_none_or(|selected| selected == *platform) {
                    let dir = root.join(platform.name());
                    self.generated(&dir)?;
                    if *platform == Platform::Android && !dir.is_symlink() {
                        for profile in ["debug", "release"] {
                            let variant = dir.join(profile);
                            if !variant.is_symlink() {
                                self.generated(&variant.join("generated"))?;
                            }
                        }
                    }
                }
            }
        }
        Ok(ExitCode::SUCCESS)
    }

    fn generated(&self, dir: &Path) -> Result<()> {
        let marker = dir.join(".maui-generated");
        if dir.is_dir() && !dir.is_symlink() && !marker.is_symlink() && marker.is_file() {
            if self.dry_run {
                println!("Would remove {}", dir.display());
            } else {
                fs::remove_dir_all(dir)?;
                println!("Removed {}", dir.display());
            }
        }
        Ok(())
    }
}
