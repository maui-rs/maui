//! Single-package plugins and workspaces with one Cargo package per implementation.
use super::{Implementation, PackageName, Platform, create::Library, write_new};
use anyhow::Result;
use maui_build::{DEFAULT_PROJECT_VERSION, Organization};
use std::{fs, path::Path};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Layout {
    Single,
    Federated,
}

// Minimum API required by the bundled plugin templates. Do not derive it from the CLI.
pub(super) const SDK_MINIMUM: &str = "0.9.4";

const INTERFACE: &str = include_str!("../templates/api.rs");

fn swift_package(dir: &Path, ident: &str) -> Result<()> {
    fs::create_dir_all(dir.join("Sources"))?;
    write_new(
        dir,
        ".gitignore",
        include_str!("../templates/apple/gitignore"),
    )?;
    write_new(
        dir,
        "Package.swift",
        &include_str!("../templates/apple/Package.swift")
            .replace("__MODULE__", &format!("Maui{ident}")),
    )?;
    write_new(
        dir,
        "Sources/DeviceInfo.swift",
        &include_str!("../templates/apple/DeviceInfo.swift")
            .replace("__SYMBOL__", &format!("maui_{ident}_level")),
    )
}

fn swift_build(root: &Path, platforms: &[Platform], ident: &str, layout: Layout) -> Result<()> {
    let mut targets = String::new();
    if platforms.contains(&Platform::Macos) {
        targets.push_str(r#"        "aarch64-apple-darwin" | "x86_64-apple-darwin" => ("macosx", "macosx12.0", "", "platforms/macos"),
"#);
    }
    if platforms.contains(&Platform::Ios) {
        targets.push_str(r#"        "aarch64-apple-ios" => ("iphoneos", "ios15.0", "", "platforms/ios"),
        "aarch64-apple-ios-sim" | "x86_64-apple-ios" => ("iphonesimulator", "ios15.0", "-simulator", "platforms/ios"),
"#);
    }
    if platforms.contains(&Platform::Tvos) {
        targets.push_str(r#"        "aarch64-apple-tvos" => ("appletvos", "tvos15.0", "", "platforms/tvos"),
        "aarch64-apple-tvos-sim" => ("appletvsimulator", "tvos15.0", "-simulator", "platforms/tvos"),
"#);
    }
    if platforms.contains(&Platform::Watchos) {
        targets.push_str(r#"        "aarch64-apple-watchos" => ("watchos", "watchos26.0", "", "platforms/watchos"),
        "aarch64-apple-watchos-sim" => ("watchsimulator", "watchos26.0", "-simulator", "platforms/watchos"),
"#);
    }
    if !targets.is_empty() {
        if layout == Layout::Federated {
            targets = targets
                .replace("platforms/ios", ".")
                .replace("platforms/watchos", ".")
                .replace("platforms/tvos", ".")
                .replace("platforms/macos", ".");
        }
        write_new(
            root,
            "build.rs",
            &include_str!("../templates/apple/build.rs")
                .replace("__MODULE__", &format!("Maui{ident}"))
                .replace("__TARGETS__", targets.trim_end()),
        )?;
    }
    Ok(())
}

fn platform_source(
    dir: &Path,
    ident: &str,
    platform: Platform,
    kind: Implementation,
    layout: Layout,
    org: &Organization,
    metadata: &mut String,
) -> Result<()> {
    let name = platform.name();
    let (backend, source) = match (kind, platform) {
        (_, Platform::MpWechat) => {
            write_new(dir, "index.ts", include_str!("../templates/mp-wechat.ts"))?;
            (
                "typescript",
                include_str!("../templates/mp-wechat.rs").to_owned(),
            )
        }
        (
            Implementation::Native,
            Platform::Ios | Platform::Tvos | Platform::Watchos | Platform::Macos,
        ) => {
            swift_package(dir, ident)?;
            if layout == Layout::Federated {
                swift_build(dir, &[platform], ident, layout)?;
            }
            (
                "swiftpm",
                include_str!("../templates/apple/implementation.rs")
                    .replace("__SYMBOL__", &format!("maui_{ident}_level")),
            )
        }
        (Implementation::Native, Platform::Ohos) => {
            ("ndk", include_str!("../templates/ohos.rs").to_owned())
        }
        (Implementation::Native, Platform::Android) => {
            let namespace = org.android_plugin_package(ident);
            write_new(
                dir,
                "PlatformPlugin.kt",
                &include_str!("../templates/android/PlatformPlugin.kt")
                    .replace("__PACKAGE__", &maui_build::kotlin_package(&namespace)),
            )?;
            let symbol = format!(
                "Java_{}_PlatformPlugin_publishLevel",
                namespace.replace('_', "_1").replace('.', "_")
            );
            (
                "kotlin",
                include_str!("../templates/android/implementation.rs").replace("__JNI__", &symbol),
            )
        }
        (Implementation::Rust, _)
        | (
            Implementation::Native,
            Platform::Linux | Platform::Freebsd | Platform::Windows | Platform::Web,
        ) => ("rust", include_str!("../templates/platform.rs").to_owned()),
    };
    write_new(dir, "mod.rs", &source.replace("__PLATFORM__", name))?;
    if backend != "rust" {
        metadata.push_str(&format!(
            "\n[package.metadata.maui.plugin.{name}]\nbackend = {backend:?}\n"
        ));
        if layout == Layout::Federated {
            match backend {
                "typescript" => metadata.push_str("entry = \"index.ts\"\n"),
                "kotlin" => metadata.push_str("entry = \"PlatformPlugin.kt\"\n"),
                _ => {}
            }
        }
    }
    Ok(())
}

fn child_package(root: &Path, name: &str, deps: &str, code: &str) -> Result<()> {
    fs::create_dir_all(root.join("src"))?;
    write_new(
        root,
        "Cargo.toml",
        &format!(
            "[package]\nname = {name:?}\nversion.workspace = true\nedition = \"2024\"\npublish.workspace = true\n{deps}"
        ),
    )?;
    write_new(root, "src/lib.rs", code)
}

fn implementation(platform: Platform, directory: &str) -> String {
    let condition = platform.dependency_condition();
    let (arg, service) = if platform == Platform::MpWechat {
        ("services", "platform::PlatformInfo(services.adapter()?)")
    } else {
        ("_", "platform::PlatformInfo")
    };
    format!(
        "    {condition} => {{\n        #[path = \"../{directory}mod.rs\"]\n        mod platform;\n        fn implementation({arg}: &Services) -> Result<Rc<dyn DeviceInfo>, &'static str> {{\n            Ok(Rc::new({service}))\n        }}\n    }}\n"
    )
}

fn service(interface: &str, modules: &str) -> String {
    let implementations = format!(
        "cfg_select! {{\n{modules}    _ => {{\n        fn implementation(_: &Services) -> Result<Rc<dyn DeviceInfo>, &'static str> {{\n            Err(\"unsupported platform\")\n        }}\n    }}\n}}"
    );
    include_str!("../templates/plugin.rs")
        .replace("__INTERFACE__", interface.trim_end())
        .replace("__IMPLEMENTATIONS__", &implementations)
}

pub(super) fn files(
    root: &Path,
    platforms: &[Platform],
    package: &PackageName,
    kind: Implementation,
    layout: Layout,
    runtime: &str,
    org: &Organization,
) -> Result<Library> {
    let ident = package.0.replace('-', "_");
    let names = platforms.iter().map(|p| p.name()).collect::<Vec<_>>();
    let mut metadata = format!("\n[package.metadata.maui.plugin]\nplatforms = {names:?}\n");
    let mut dependencies = String::new();
    let mut workspace = String::from("[workspace]\n");
    let mut modules = String::new();
    if layout == Layout::Single {
        for &platform in platforms {
            let path = format!("platforms/{}/", platform.name());
            let dir = root.join(&path);
            fs::create_dir_all(&dir)?;
            platform_source(&dir, &ident, platform, kind, layout, org, &mut metadata)?;
            modules.push_str(&implementation(platform, &path));
        }
        if kind == Implementation::Native {
            swift_build(root, platforms, &ident, layout)?;
        }
        dependencies.push_str(&format!("maui_plugin = {{ {runtime} }}\n"));
        if platforms.contains(&Platform::MpWechat) {
            dependencies.push_str(&format!(
                "\n[target.'cfg({})'.dependencies]\nmaui_plugin = {{ {runtime}, features = [\"host\"] }}\n",
                Platform::MpWechat.dependency_condition()
            ));
        }
        let lib = service(INTERFACE, &modules);
        dependencies.push_str(&metadata);
        return Ok(Library {
            dependencies,
            lib,
            workspace,
        });
    }

    // Inherited requirements keep path development and packaged builds in sync.
    workspace.push_str(&format!(
        "\n[workspace.package]\nversion = {DEFAULT_PROJECT_VERSION:?}\npublish = false\n\n[workspace.dependencies]\n"
    ));
    let api = format!("{ident}_api");
    let interface = format!("pub use {api}::DeviceInfo;");
    child_package(
        &root.join("api"),
        &api,
        "\n[dependencies]\nmaui_plugin.workspace = true\n",
        INTERFACE,
    )?;
    workspace.push_str(&format!(
        "maui_plugin = {{ {runtime} }}\n{api} = {{ path = \"api\", version = \">={DEFAULT_PROJECT_VERSION}\" }}\n"
    ));
    dependencies.push_str(&format!(
        "maui_plugin.workspace = true\n{api}.workspace = true\n"
    ));
    metadata.push_str(&format!("api-package = {api:?}\n"));
    let mut features = String::new();
    let mut defaults = Vec::new();
    for &platform in platforms {
        let name = platform.name();
        let path = format!("platforms/{name}");
        let dir = root.join(&path);
        let provider = format!("{ident}_{}", name.replace('-', "_"));
        let feature = format!("default-{name}");
        defaults.push(feature.clone());
        features.push_str(&format!("{feature} = [\"dep:{provider}\"]\n"));
        workspace.push_str(&format!(
            "{provider} = {{ path = {path:?}, version = \">={DEFAULT_PROJECT_VERSION}\" }}\n"
        ));
        dependencies.push_str(&format!(
            "\n[target.'cfg({})'.dependencies]\n{provider} = {{ workspace = true, optional = true }}\n",platform.dependency_condition()));
        metadata.push_str(&format!(
            "\n[package.metadata.maui.plugin.{name}]\ndefault-package = {provider:?}\n"
        ));
        let mut child = format!(
            "\n[package.metadata.maui]\norg = \"{org}\"\n\n[package.metadata.maui.plugin]\nimplements = {:?}\nplatforms = [{name:?}]\n",
            package.0
        );
        fs::create_dir_all(&dir)?;
        platform_source(&dir, &provider, platform, kind, layout, org, &mut child)?;
        let condition = platform.dependency_condition();
        let runtime = if platform == Platform::MpWechat {
            "maui_plugin = { workspace = true, features = [\"host\"] }"
        } else {
            "maui_plugin.workspace = true"
        };
        child.push_str(&format!(
            "\n[dependencies]\n{runtime}\n{api}.workspace = true\n"
        ));
        modules.push_str(&format!(
            "    all({condition}, feature = {feature:?}) => {{ pub use {provider}::register; }}\n"
        ));
        let code = service(&interface, &implementation(platform, ""));
        child_package(&dir, &provider, &child, &code)?;
    }
    let lib = format!(
        "{interface}\n\ncfg_select! {{\n{modules}    _ => {{\n        pub fn register(_: &mut maui_plugin::Services) -> Result<(), &'static str> {{\n            Err(\"no default implementation for this target\")\n        }}\n    }}\n}}\n"
    );
    dependencies.push_str(&format!(
        "\n[features]\ndefault = {defaults:?}\n{features}{metadata}"
    ));
    Ok(Library {
        dependencies,
        lib,
        workspace,
    })
}
