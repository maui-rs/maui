//! Development sessions own the process they start. Rebuilds run serially and
//! only replace a working app after the next build has succeeded.
mod terminal;

use self::terminal::Key;
use anyhow::{Context, Result, ensure};
use maui_build::{Build, Platform};
use notify::{Config, Event, EventKind, PollWatcher, RecursiveMode, Watcher};
use serde::Deserialize;
use std::{
    collections::BTreeSet,
    ffi::OsString,
    path::{Path, PathBuf},
    process::{Child, Command, ExitCode, Stdio},
    sync::mpsc::{self, Sender},
    time::Duration,
};

pub(super) struct Inputs<'a> {
    pub manifest: Option<&'a Path>,
    pub options: &'a Build,
    pub platform: Option<Platform>,
    pub example: bool,
}

#[derive(Deserialize)]
struct Graph {
    workspace_root: PathBuf,
    target_directory: PathBuf,
    packages: Vec<Package>,
}

#[derive(Deserialize)]
struct Package {
    source: Option<String>,
    manifest_path: PathBuf,
    targets: Vec<Target>,
    dependencies: Vec<Dependency>,
}

#[derive(Deserialize)]
struct Target {
    src_path: PathBuf,
    kind: Vec<String>,
}

#[derive(Deserialize)]
struct Dependency {
    path: Option<PathBuf>,
}

#[derive(Clone, Copy)]
enum Change {
    Changed,
    Manifest,
    Rebuild,
    Quit,
}

impl Inputs<'_> {
    // Metadata is discovery only. Don't fetch dependencies for unrelated targets
    // or modify the lockfile. Fall back to workspace and direct path dependencies.
    #[expect(
        clippy::disallowed_methods,
        reason = "read the local Cargo dependency graph"
    )]
    fn graph(&self) -> Result<Graph> {
        let mut cmd = Command::new("cargo");
        cmd.args(["metadata", "--format-version=1", "--offline", "--locked"]);
        if let Some(path) = self.manifest {
            cmd.arg("--manifest-path").arg(path);
        }
        if !self.options.features.is_empty() {
            cmd.arg("--features").arg(self.options.features.join(","));
        }
        let mut output = cmd.output()?;
        if !output.status.success() {
            output = cmd.arg("--no-deps").output()?;
        }
        ensure!(
            output.status.success(),
            "cargo metadata failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        Ok(serde_json::from_slice(&output.stdout)?)
    }

    fn subscribe(&self, tx: Sender<Change>) -> Result<Box<dyn Watcher>> {
        let graph = self.graph()?;
        let mut roots = BTreeSet::from([graph.workspace_root]);
        let mut trees = BTreeSet::new();
        for package in graph.packages.into_iter().filter(|p| p.source.is_none()) {
            let root = package
                .manifest_path
                .parent()
                .context("missing package directory")?;
            roots.insert(root.to_owned());
            for dep in package.dependencies {
                if let Some(path) = dep.path.filter(|p| p.is_dir()) {
                    roots.insert(path);
                }
            }
            for target in package.targets {
                if target.kind.iter().any(|kind| {
                    matches!(kind.as_str(), "test" | "bench")
                        || (kind == "example" && !self.example)
                }) {
                    continue;
                }
                if let Some(dir) = target.src_path.parent()
                    && dir != root
                    && dir.is_dir()
                    && !dir.starts_with(root.join("src"))
                {
                    trees.insert(dir.to_owned());
                }
            }
        }
        for root in &roots {
            for name in ["src", "assets", "resources", "templates", ".cargo"] {
                trees.insert(root.join(name));
            }
            if let Some(p) = self.platform {
                trees.insert(root.join("platforms").join(p.name()));
            }
            if self.example {
                trees.insert(root.join("examples"));
            }
        }
        trees.retain(|p| p.is_dir());
        let output = self
            .options
            .output_dir
            .as_ref()
            .map(|dir| dir.canonicalize())
            .transpose()?;
        let sources = trees.clone();
        let event_handler = move |result: notify::Result<Event>| {
            let event = match result {
                Ok(event) if !matches!(event.kind, EventKind::Access(_)) => event,
                Ok(_) => return,
                Err(error) => {
                    eprintln!("File watcher: {error}");
                    return;
                }
            };
            for path in event.paths {
                if path.starts_with(&graph.target_directory)
                    || output.as_ref().is_some_and(|dir| path.starts_with(dir))
                {
                    continue;
                }
                let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                if name.starts_with('.')
                    || name.ends_with('~')
                    || name.ends_with(".tmp")
                    || name.ends_with(".swp")
                {
                    continue;
                }
                let signal = match name {
                    "Cargo.toml" | "Cargo.lock" => Change::Manifest,
                    "rust-toolchain" | "rust-toolchain.toml" => Change::Changed,
                    _ => {
                        // Only watch package-root Rust files, not e.g. logs written
                        // by the process itself. Ignore native build intermediates.
                        if let Some(rel) =
                            sources.iter().find_map(|root| path.strip_prefix(root).ok())
                        {
                            if path.is_dir()
                                || rel.components().any(|part| {
                                    matches!(
                                        part.as_os_str().to_str(),
                                        Some(
                                            "node_modules"
                                                | ".gradle"
                                                | ".git"
                                                | "target"
                                                | "build"
                                                | ".hvigor"
                                                | "oh_modules"
                                        )
                                    )
                                })
                            {
                                continue;
                            }
                        } else if !path.extension().is_some_and(|e| e == "rs") {
                            continue;
                        }
                        Change::Changed
                    }
                };
                let _ = tx.send(signal);
            }
        };
        let register = |mut watcher: Box<dyn Watcher>| -> Result<Box<dyn Watcher>> {
            let mut paths = watcher.paths_mut();
            for path in &roots {
                paths
                    .add(path, RecursiveMode::NonRecursive)
                    .with_context(|| format!("watching {}", path.display()))?;
            }
            for path in &trees {
                paths
                    .add(path, RecursiveMode::Recursive)
                    .with_context(|| format!("watching {}", path.display()))?;
            }
            paths.commit()?;
            Ok(watcher)
        };
        match notify::recommended_watcher(event_handler.clone())
            .map_err(anyhow::Error::from)
            .and_then(|watcher| register(Box::new(watcher)))
        {
            Ok(watcher) => Ok(watcher),
            Err(error) => {
                if !self.options.quiet {
                    eprintln!(
                        "Native file watching unavailable ({error:#}). Polling local sources."
                    );
                }
                let config = Config::default()
                    .with_poll_interval(Duration::from_millis(800))
                    .with_compare_contents(true);
                register(Box::new(PollWatcher::new(event_handler, config)?))
            }
        }
    }
}

pub(super) fn watch(
    inputs: Inputs<'_>,
    mut rebuild: impl FnMut() -> Result<()>,
) -> Result<ExitCode> {
    rebuild()?;
    let (tx, rx) = mpsc::channel();
    let mut watcher = inputs.subscribe(tx.clone())?;
    let keys = tx.clone();
    let _terminal = terminal::listen(move |key| {
        let event = match key {
            Key::Reload | Key::Restart => Change::Rebuild,
            Key::Help => {
                eprintln!("Press r or R to rebuild, q to quit.");
                return;
            }
            Key::Quit => Change::Quit,
        };
        let _ = keys.send(event);
    })?;
    if !inputs.options.quiet {
        eprintln!("Watching local sources. Press r or R to rebuild, q to quit.");
    }
    'session: while let Ok(mut event) = rx.recv() {
        let mut manifest = false;
        loop {
            match event {
                Change::Quit => break 'session,
                Change::Manifest => manifest = true,
                Change::Rebuild => break,
                Change::Changed => {}
            }
            match rx.recv_timeout(Duration::from_millis(200)) {
                Ok(next) => event = next,
                Err(_) => break,
            }
        }
        if !inputs.options.quiet {
            eprintln!("Rebuilding…");
        }
        if let Err(error) = rebuild() {
            eprintln!("{error:#}\nWaiting for the next change.");
        } else if manifest {
            match inputs.subscribe(tx.clone()) {
                Ok(next) => watcher = next,
                Err(error) => eprintln!("Could not update watched paths: {error:#}"),
            }
        }
    }
    drop(watcher);
    Ok(ExitCode::SUCCESS)
}

fn print_keys() {
    eprintln!("MAUI run key commands.");
    eprintln!("r, R  Rebuild and restart (resets in-memory state).");
    eprintln!("h     Show this help.");
    eprintln!("q     Quit.");
}

// Unlike build --watch, a run session only rebuilds on a key press. All
// targets use the same input loop, including browsers and mobile devices.
pub(super) fn run(
    quiet: bool,
    mut launch: impl FnMut(&mut Desktop) -> Result<()>,
) -> Result<ExitCode> {
    let mut desktop = Desktop::default();
    launch(&mut desktop)?;
    let (tx, rx) = mpsc::channel();
    let _terminal = terminal::listen(move |key| {
        let _ = tx.send(key);
    })?;
    if !quiet {
        print_keys();
    }
    loop {
        let key = if let Some(child) = &mut desktop.child {
            // Closing the last application window should return to the shell.
            if let Some(status) = child.try_wait()? {
                return Ok(ExitCode::from(status.code().unwrap_or(1) as u8));
            }
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(key) => key,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        } else {
            rx.recv()?
        };
        match key {
            Key::Quit => break,
            Key::Help => print_keys(),
            Key::Reload | Key::Restart => {
                if !quiet {
                    eprintln!("Rebuilding…");
                }
                if let Err(error) = launch(&mut desktop) {
                    eprintln!("{error:#}\nFix the error and press r or R to retry.");
                }
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}

// Use Cargo's artifact path so custom target directories, examples and
// cross-workspace invocations all select the executable that was just built.
#[expect(
    clippy::disallowed_methods,
    reason = "read build output before replacing a running process"
)]
pub(super) fn executable(mut build: Command) -> Result<PathBuf> {
    let output = build
        .arg("--message-format=json-render-diagnostics")
        .stderr(Stdio::inherit())
        .output()?;
    ensure!(output.status.success(), "cargo build failed");
    let mut exe = None;
    for line in output
        .stdout
        .split(|b| *b == b'\n')
        .filter(|line| !line.is_empty())
    {
        let value: serde_json::Value = serde_json::from_slice(line)?;
        if value["reason"] == "compiler-artifact"
            && let Some(path) = value["executable"].as_str()
            && value["target"]["kind"]
                .as_array()
                .is_some_and(|kinds| kinds.iter().any(|k| k == "bin" || k == "example"))
        {
            ensure!(
                exe.is_none(),
                "multiple executable targets, specify --bin, --package or --example"
            );
            exe = Some(PathBuf::from(path));
        }
    }
    exe.context("no runnable target, specify --bin or --example")
}

#[derive(Default)]
pub(super) struct Desktop {
    child: Option<Child>,
    #[cfg(windows)]
    image: Option<tempfile::TempPath>,
}

impl Desktop {
    fn stop(&mut self) -> Result<()> {
        if let Some(child) = &mut self.child {
            if child.try_wait()?.is_none() {
                child.kill()?;
            }
            child.wait()?;
        }
        self.child = None;
        Ok(())
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "own the desktop child and reserve stdin for the reload session"
    )]
    pub(super) fn restart(&mut self, path: &Path, args: &[OsString]) -> Result<()> {
        ensure!(path.is_file(), "missing executable {}", path.display());
        // Windows locks the running image. Keep Cargo's output writable.
        #[cfg(windows)]
        let image = {
            let temp = tempfile::Builder::new()
                .suffix(".exe")
                .tempfile_in(path.parent().context("missing executable directory")?)?
                .into_temp_path();
            std::fs::copy(path, &temp)?;
            temp
        };
        #[cfg(windows)]
        let path: &Path = &image;
        self.stop()?;
        self.child = Some(
            Command::new(path)
                .args(args)
                .stdin(Stdio::null())
                .spawn()
                .with_context(|| format!("could not start {}", path.display()))?,
        );
        #[cfg(windows)]
        {
            self.image = Some(image);
        }
        Ok(())
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}
