//! Project templates share a single application scaffold, including library examples.
use super::{
    DependencySource, Implementation, PackageName, Platform, dependency_source, plugin, write_new,
};
use anyhow::{Context, Result, ensure};
use clap::{Args, ValueEnum};
use maui_build::{DEFAULT_PROJECT_VERSION, Organization};
use plugin::Layout;
use std::{
    collections::BTreeSet,
    env, fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, PartialEq, ValueEnum)]
enum Template {
    /// A runnable MAUI app.
    App,
    /// A reusable Rust library for MAUI.
    Package,
    /// A platform service exposed through a Rust API.
    Plugin,
}

#[derive(Clone, Copy, Default, ValueEnum)]
#[value(rename_all = "snake_case")]
enum Sample {
    /// A button that increments a counter.
    #[default]
    Counter,
    /// Center a greeting in the window.
    HelloWorld,
    /// Render only visible rows in a long list.
    UniformList,
}

pub(super) struct Library {
    pub metadata: String,
    pub dependencies: String,
    pub lib: String,
    pub workspace: String,
}

#[derive(Args)]
pub(super) struct Create {
    /// New directory or empty repository. Use . for the working directory.
    #[arg(required_unless_present = "list_samples")]
    directory: Option<PathBuf>,
    /// Project type.
    #[arg(short, long, value_enum, default_value_t = Template::App)]
    template: Template,
    /// Start an app with a minimal view instead of the counter.
    #[arg(short = 'e', long)]
    empty: bool,
    /// Start an app from a bundled example.
    #[arg(short, long, value_enum, conflicts_with = "empty")]
    sample: Option<Sample>,
    /// List the available app examples without creating a project.
    #[arg(long, exclusive = true)]
    list_samples: bool,
    /// Skip the standalone example app for a package or plugin.
    #[arg(long)]
    no_example: bool,
    /// Supported platforms for the project and its example, separated by commas. Defaults to all.
    #[arg(long, visible_alias = "platform", value_enum, value_delimiter = ',')]
    platforms: Vec<Platform>,
    /// Add native code to a plugin on supported platforms.
    #[arg(long)]
    native: bool,
    /// Split a plugin into a public crate, an interface and target-specific crates.
    #[arg(long)]
    federated: bool,
    /// Override the package name inferred from the directory.
    #[arg(long, visible_alias = "project-name")]
    name: Option<String>,
    /// Reverse-domain prefix for app IDs and Android plugins, e.g. com.example.
    #[arg(long, default_value_t = Organization::default())]
    org: Organization,
    /// Set the Cargo package description.
    #[arg(long)]
    description: Option<String>,
    /// Use a local MAUI checkout instead of the default dependencies (also MAUI_SDK).
    #[arg(long)]
    sdk: Option<PathBuf>,
}

// Use all targets for scaffolding, but keep an omitted platform list implicit
// in application and library manifests. Service plugins list each implementation.
fn selected_platforms(requested: &[Platform]) -> &[Platform] {
    if requested.is_empty() {
        Platform::value_variants()
    } else {
        requested
    }
}

impl Create {
    pub(super) fn run(mut self) -> Result<()> {
        if self.list_samples {
            for sample in Sample::value_variants() {
                if let Some(value) = sample.to_possible_value() {
                    println!(
                        "{:<16} {}",
                        value.get_name(),
                        value.get_help().map(|h| h.to_string()).unwrap_or_default()
                    );
                }
            }
            return Ok(());
        }
        let sdk = self
            .sdk
            .take()
            .or_else(|| env::var_os("MAUI_SDK").map(PathBuf::from));
        self.generate(&dependency_source(
            sdk,
            Path::new(env!("CARGO_MANIFEST_DIR")),
        )?)
    }

    fn validated_platforms(&self) -> Result<&[Platform]> {
        ensure!(
            !self.empty || self.template == Template::App,
            "--empty requires an app"
        );
        ensure!(
            !self.no_example || self.template != Template::App,
            "--no-example requires a package or plugin"
        );
        ensure!(
            !self.federated || self.template == Template::Plugin,
            "--federated requires a plugin"
        );
        let selected = selected_platforms(&self.platforms);
        if self.native {
            let native_target = selected.iter().any(|p| {
                matches!(
                    p,
                    Platform::Ios
                        | Platform::Tvos
                        | Platform::Watchos
                        | Platform::Macos
                        | Platform::Android
                        | Platform::Ohos
                        | Platform::MpWechat
                )
            });
            ensure!(
                self.template == Template::Plugin && native_target,
                "--native requires a plugin targeting macos, ios, tvos, watchos, android, ohos or mp-wechat"
            );
        }
        ensure!(
            selected.iter().collect::<BTreeSet<_>>().len() == selected.len(),
            "repeated platform"
        );
        Ok(selected)
    }

    pub(super) fn generate(self, source: &DependencySource) -> Result<()> {
        let selected = self.validated_platforms()?;
        if let Some(text) = &self.description {
            ensure!(
                !text.trim().is_empty() && !text.chars().any(char::is_control),
                "--description must be a non-empty line"
            );
        }
        ensure!(
            self.sample.is_none() || self.template == Template::App,
            "--sample requires an app"
        );
        let directory = self
            .directory
            .as_deref()
            .context("expected a project directory")?;
        let path = std::path::absolute(directory)?;
        let name = PackageName::parse(
            self.name
                .as_deref()
                .or_else(|| path.file_name()?.to_str())
                .context("specify a Rust package name using --name")?
                .to_owned(),
        )?;
        let root = prepare(&path)?;
        let view = match self.template {
            Template::App if self.empty => View::Empty,
            Template::App => View::Sample(self.sample.unwrap_or_default()),
            Template::Package => {
                Library {
                    metadata: String::new(),
                    dependencies: format!(
                        "maui = {{ {}, default-features = false }}\n",
                        source.dependency_from(&root, "maui")?
                    ),
                    lib: include_str!("../templates/package.rs").to_owned(),
                    workspace: "[workspace]\n".to_owned(),
                }
                .write(&root, &name, &self, &self.platforms)?;
                View::Package(&name.0)
            }
            Template::Plugin => {
                let kind = if self.native {
                    Implementation::Native
                } else {
                    Implementation::Rust
                };
                let layout = if self.federated {
                    Layout::Federated
                } else {
                    Layout::Single
                };
                plugin::files(
                    &root,
                    selected,
                    &name,
                    kind,
                    layout,
                    &source.dependency_from(&root, "maui_plugin")?,
                    &self.org,
                )?
                .write(&root, &name, &self, selected)?;
                View::Plugin(&name.0)
            }
        };

        let example = self.template != Template::App && !self.no_example;
        if example {
            let dir = root.join("example");
            fs::create_dir(&dir)?;
            app(
                &dir,
                &format!("{}_example", name.0),
                source,
                &self.platforms,
                view,
                &self.org,
                None,
            )?;
        } else if self.template == Template::App {
            app(
                &root,
                &name.0,
                source,
                &self.platforms,
                view,
                &self.org,
                self.description.as_deref(),
            )?;
        }

        println!("Created {} in {}.", name.0, directory.display());
        if directory != Path::new(".") {
            println!("  cd {directory:?}");
        }
        match self.template {
            Template::App => (),
            Template::Package => println!("  cargo check"),
            Template::Plugin if self.federated => println!("  cargo test --workspace"),
            Template::Plugin => println!("  cargo test"),
        }
        if example {
            println!("  cd example");
        }
        if !self.no_example {
            println!("  {}", run_hint(selected));
        }
        Ok(())
    }
}

fn prepare(path: &Path) -> Result<PathBuf> {
    if path.exists() {
        ensure!(
            path.is_dir() && !path.is_symlink(),
            "expected a directory: {}",
            path.display()
        );
        for entry in fs::read_dir(path)? {
            let entry = entry?;
            ensure!(
                entry.file_name() == ".git" && !entry.file_type()?.is_symlink(),
                "{} must be a new or empty directory",
                path.display()
            );
        }
    } else {
        fs::create_dir_all(path).with_context(|| format!("could not create {}", path.display()))?;
    }
    Ok(path.canonicalize()?)
}

impl Library {
    fn write(
        self,
        root: &Path,
        name: &PackageName,
        options: &Create,
        targets: &[Platform],
    ) -> Result<()> {
        let mut manifest = package_header(
            &name.0,
            options.template,
            &options.org,
            options.description.as_deref(),
            options.federated,
            targets,
        );
        manifest.push_str(&self.metadata);
        manifest.push_str(&format!(
            "\n[dependencies]\n{}\n{}",
            self.dependencies, self.workspace
        ));
        fs::create_dir(root.join("src"))?;
        write_new(root, "src/lib.rs", &self.lib)?;
        finish(root, &manifest, GITIGNORE)
    }
}

fn package_header(
    name: &str,
    template: Template,
    org: &Organization,
    description: Option<&str>,
    federated: bool,
    platforms: &[Platform],
) -> String {
    let version = if federated {
        "version.workspace = true\npublish.workspace = true".to_owned()
    } else {
        format!("version = {DEFAULT_PROJECT_VERSION:?}\npublish = false")
    };
    let mut header = format!("[package]\nname = {name:?}\n{version}\nedition = \"2024\"\n");
    if let Some(text) = description {
        header.push_str(&format!(
            "description = {}\n",
            toml::Value::String(text.into())
        ));
    }
    if template == Template::Package {
        header.push_str("keywords = [\"maui\"]\n\n[package.metadata.maui]\n");
    } else {
        header.push_str(&format!("\n[package.metadata.maui]\norg = \"{org}\"\n"));
    }
    if !platforms.is_empty() {
        let targets = platforms.iter().map(|p| p.name()).collect::<Vec<_>>();
        header.push_str(&format!("platforms = {targets:?}\n"));
    }
    header
}

fn run_hint(selected: &[Platform]) -> String {
    if selected.iter().any(|p| p.name() == env::consts::OS) {
        "maui run".into()
    } else if selected[0] == Platform::MpWechat {
        "maui build mp-wechat".into()
    } else {
        format!("maui run {}", selected[0].name())
    }
}

const GITIGNORE: &str = include_str!("../templates/gitignore");

fn finish(root: &Path, manifest: &str, gitignore: &str) -> Result<()> {
    write_new(root, ".gitignore", gitignore)?;
    write_new(root, "Cargo.toml", manifest)
}

enum View<'a> {
    Sample(Sample),
    Empty,
    Package(&'a str),
    Plugin(&'a str),
}

fn app(
    root: &Path,
    name: &str,
    source: &DependencySource,
    requested: &[Platform],
    view: View<'_>,
    org: &Organization,
    description: Option<&str>,
) -> Result<()> {
    let mut manifest = package_header(name, Template::App, org, description, false, requested);
    let selected = selected_platforms(requested);
    if selected.iter().any(|p| *p != Platform::MpWechat) {
        manifest.push_str("icon = \"assets/icon.png\"\n");
    }
    if selected.iter().any(|p| p.is_desktop()) {
        manifest.push_str("\n[package.metadata.maui.window]\nwidth = 500\nheight = 500\n");
    }
    manifest.push_str(&format!(
        "\n[dependencies]\nmaui = {{ {}, features = [\"plugins\"] }}\nmaui_platform = {{ {} }}\n",
        source.dependency_from(root, "maui")?,
        source.dependency_from(root, "maui_platform")?
    ));
    if let View::Package(parent) | View::Plugin(parent) = view {
        manifest.push_str(&format!("{parent} = {{ path = \"..\" }}\n"));
    }
    // An example has its own lockfile and must never be released with its parent.
    manifest.push_str(&format!(
        "\n[build-dependencies]\nmaui_build = {{ {} }}\n",
        source.dependency_from(root, "maui_build")?
    ));

    // These defaults belong to the standalone application, never the plugin
    // or library it demonstrates. Existing workspaces keep their own profiles.
    manifest.push_str(
        r#"
[profile.release]
lto = "thin"
codegen-units = 1
strip = "symbols"

[workspace]
"#,
    );

    let (entry, ui) = match view {
        View::Sample(Sample::Counter) => ("Counter", include_str!("../templates/ui.rs").to_owned()),
        View::Sample(Sample::HelloWorld) => (
            "AppView",
            include_str!("../templates/hello_world.rs").to_owned(),
        ),
        View::Sample(Sample::UniformList) => (
            "AppView",
            include_str!("../templates/uniform_list.rs").to_owned(),
        ),
        View::Empty => ("AppView", include_str!("../templates/empty.rs").to_owned()),
        View::Package(parent) => (
            "AppView",
            include_str!("../templates/package_example.rs")
                .replace("__PACKAGE__", &parent.replace('-', "_")),
        ),
        View::Plugin(parent) => (
            "AppView",
            include_str!("../templates/plugin_example.rs")
                .replace("__PACKAGE__", &parent.replace('-', "_")),
        ),
    };
    maui_build::scaffold(root, name, DEFAULT_PROJECT_VERSION, org, selected)?;
    fs::create_dir(root.join("src"))?;
    write_new(
        root,
        "src/main.rs",
        &include_str!("../templates/app.rs").replace("__IDENT__", &name.replace('-', "_")),
    )?;
    write_new(root, "src/ui.rs", &ui)?;
    write_new(
        root,
        "src/lib.rs",
        &include_str!("../templates/lib.rs").replace("__VIEW__", entry),
    )?;
    write_new(root, "build.rs", include_str!("../templates/build.rs"))?;
    fs::create_dir(root.join(".cargo"))?;
    write_new(
        root,
        ".cargo/config.toml",
        include_str!("../templates/config.toml"),
    )?;
    let app_rules = include_str!("../templates/gitignore-app");
    finish(root, &manifest, &format!("{GITIGNORE}\n{app_rules}"))
}
