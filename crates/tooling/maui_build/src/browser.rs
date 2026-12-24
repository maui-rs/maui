//! Installed browsers are local Web devices. Discovery never starts a browser.
use crate::{Device, Platform, tools};
use anyhow::{Context, Result};
use std::{env, path::PathBuf};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Browser {
    id: &'static str,
    name: &'static str,
    setting: &'static str,
    commands: &'static [&'static str],
    #[cfg(windows)]
    windows_path: &'static str,
}

const BROWSERS: [Browser; 2] = [
    Browser {
        id: "chrome",
        name: "Google Chrome",
        setting: "MAUI_CHROME",
        commands: &["google-chrome", "google-chrome-stable", "chrome"],
        #[cfg(windows)]
        windows_path: "Google/Chrome/Application/chrome.exe",
    },
    Browser {
        id: "edge",
        name: "Microsoft Edge",
        setting: "MAUI_EDGE",
        commands: &["microsoft-edge", "microsoft-edge-stable", "msedge"],
        #[cfg(windows)]
        windows_path: "Microsoft/Edge/Application/msedge.exe",
    },
];

impl Browser {
    pub fn from_id(id: &str) -> Option<Self> {
        BROWSERS.into_iter().find(|b| b.id.eq_ignore_ascii_case(id))
    }

    /// Resolve the selected browser before building. An explicit override takes
    /// precedence over standard install locations and PATH.
    pub fn executable(self) -> Result<PathBuf> {
        if let Some(path) = tools::configured(self.setting) {
            return executable(path.clone()).with_context(|| {
                format!("{} is not an executable: {}", self.setting, path.display())
            });
        }
        let mut paths = Vec::new();
        #[cfg(target_os = "macos")]
        for root in [
            PathBuf::from("/Applications"),
            tools::home().join("Applications"),
        ] {
            let name = self.name;
            paths.push(root.join(format!("{name}.app/Contents/MacOS/{name}")));
        }
        #[cfg(windows)]
        for dir in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"]
            .into_iter()
            .filter_map(tools::configured)
        {
            paths.push(dir.join(self.windows_path));
        }
        if let Some(path) = env::var_os("PATH") {
            for dir in env::split_paths(&path) {
                paths.extend(self.commands.iter().map(|name| dir.join(name)));
            }
        }
        paths.into_iter().find_map(executable).with_context(|| {
            format!(
                "{} was not found. Install it, set {} to its executable or use `maui run -d web`",
                self.name, self.setting
            )
        })
    }
}

fn executable(path: PathBuf) -> Option<PathBuf> {
    let file = tools::binary(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if file.metadata().ok()?.permissions().mode() & 0o111 == 0 {
            return None;
        }
    }
    Some(file)
}

pub(super) fn devices() -> impl Iterator<Item = Device> {
    BROWSERS
        .into_iter()
        .filter(|b| b.executable().is_ok())
        .map(|b| Device {
            platform: Platform::Web,
            id: b.id.into(),
            name: b.name.into(),
            state: "local".into(),
            simulator: false,
        })
}
