//! Cargo owns manifest edits, lockfile resolution and dependency sources.
use anyhow::{Context, Result, ensure};
use clap::Args;
use maui_build::Platform;
use std::{fs, path::PathBuf, process::Command};

#[derive(Args)]
struct Options {
    /// Restrict this dependency to these platforms, including its public API.
    #[arg(long, visible_alias = "platform", value_enum, value_delimiter = ',')]
    platforms: Vec<Platform>,
    /// Use a specific package manifest.
    #[arg(long)]
    manifest_path: Option<PathBuf>,
    /// Only use locally available dependencies.
    #[arg(long)]
    offline: bool,
    /// Display Cargo's proposed changes without writing them.
    #[arg(long, short = 'n')]
    dry_run: bool,
}

impl Options {
    fn command(&self, action: &str) -> Result<Command> {
        let mut cmd = Command::new("cargo");
        cmd.arg(action);
        if let Some(path) = &self.manifest_path {
            cmd.arg("--manifest-path").arg(path);
        }
        if self.offline {
            cmd.arg("--offline");
        }
        if self.dry_run {
            cmd.arg("--dry-run");
        }
        // Canonical ordering lets Cargo reuse a table regardless of input order.
        let mut platforms = self.platforms.clone();
        platforms.sort_unstable();
        platforms.dedup();
        ensure!(platforms.len() == self.platforms.len(), "repeated platform");
        let conditions = platforms
            .iter()
            .map(|p| p.dependency_condition())
            .collect::<Vec<_>>();
        let target = match conditions.as_slice() {
            [] => return Ok(cmd),
            [one] => format!("cfg({one})"),
            _ => format!("cfg(any({}))", conditions.join(", ")),
        };
        cmd.arg("--target").arg(target);
        Ok(cmd)
    }
}

#[derive(Args)]
pub(super) struct Add {
    /// Crate name, optionally followed by @version.
    #[arg(required_unless_present_any = ["path", "git"])]
    crates: Vec<String>,
    /// Local crate directory.
    #[arg(long, conflicts_with = "git")]
    path: Option<PathBuf>,
    /// Git repository containing the crate.
    #[arg(long)]
    git: Option<String>,
    #[arg(long, requires = "git", group = "reference")]
    branch: Option<String>,
    #[arg(long, requires = "git", group = "reference")]
    tag: Option<String>,
    #[arg(long, requires = "git", group = "reference")]
    rev: Option<String>,
    /// Local name for this dependency.
    #[arg(long)]
    rename: Option<String>,
    /// Enable Cargo dependency features.
    #[arg(long, short = 'F', value_delimiter = ',')]
    features: Vec<String>,
    #[arg(long)]
    no_default_features: bool,
    #[arg(long)]
    optional: bool,
    #[command(flatten)]
    options: Options,
}

impl Add {
    pub(super) fn command(self) -> Result<Command> {
        let mut cmd = self.options.command("add")?;
        if let Some(path) = self.path {
            cmd.arg("--path").arg(path);
        }
        for (arg, value) in [
            ("--git", self.git),
            ("--branch", self.branch),
            ("--tag", self.tag),
            ("--rev", self.rev),
            ("--rename", self.rename),
        ] {
            if let Some(value) = value {
                cmd.arg(arg).arg(value);
            }
        }
        if !self.features.is_empty() {
            cmd.arg("--features").arg(self.features.join(","));
        }
        if self.no_default_features {
            cmd.arg("--no-default-features");
        }
        if self.optional {
            cmd.arg("--optional");
        }
        cmd.args(self.crates);
        Ok(cmd)
    }
}

#[derive(Args)]
pub(super) struct Remove {
    /// The dependency key in Cargo.toml, including any rename.
    name: String,
    #[command(flatten)]
    options: Options,
}

impl Remove {
    #[expect(
        clippy::disallowed_methods,
        reason = "locate the manifest before running cargo remove"
    )]
    pub(super) fn command(self) -> Result<Command> {
        let mut cmd = self.options.command("remove")?;
        if self.options.platforms.is_empty() {
            let path = match self.options.manifest_path {
                Some(path) => path,
                None => {
                    let output = Command::new("cargo")
                        .args(["locate-project", "--message-format=plain"])
                        .output()?;
                    ensure!(
                        output.status.success(),
                        "{}",
                        String::from_utf8_lossy(&output.stderr)
                    );
                    PathBuf::from(String::from_utf8(output.stdout)?.trim_end())
                }
            };
            let manifest = fs::read_to_string(&path)?.parse::<toml::Table>()?;
            let contains = |table: &toml::Table| {
                table
                    .get("dependencies")
                    .and_then(toml::Value::as_table)
                    .is_some_and(|deps| deps.contains_key(&self.name))
            };
            if !contains(&manifest)
                && let Some(targets) = manifest.get("target")
            {
                let mut matches = targets
                    .as_table()
                    .context("invalid target table")?
                    .iter()
                    .filter(|(_, t)| t.as_table().is_some_and(contains));
                if let Some((key, _)) = matches.next() {
                    ensure!(
                        matches.next().is_none(),
                        "multiple target dependencies named {}. Select one with --platforms",
                        self.name
                    );
                    cmd.arg("--target").arg(key);
                }
            }
        }
        cmd.arg(self.name);
        Ok(cmd)
    }
}
