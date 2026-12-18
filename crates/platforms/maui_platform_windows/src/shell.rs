use std::ffi::OsStr;

const CREATE_NO_WINDOW: u32 = 0x0800_0000_u32;

pub(crate) fn new_std_command(program: impl AsRef<OsStr>) -> std::process::Command {
    use std::os::windows::process::CommandExt;

    let mut command = std::process::Command::new(program);
    command.creation_flags(CREATE_NO_WINDOW);
    command
}

#[derive(Clone, Copy)]
enum PwshChannel {
    Stable,
    Preview,
}

fn find_pwsh_msix_alias(
    windows_apps_directory: &std::path::Path,
    channel: PwshChannel,
) -> Option<std::path::PathBuf> {
    let executable_name = match channel {
        PwshChannel::Stable => "pwsh.exe",
        PwshChannel::Preview => "pwsh-preview.exe",
    };
    // A package-family executable path may not be a valid process entry point.
    let alias_path = windows_apps_directory.join(executable_name);
    alias_path.exists().then_some(alias_path)
}

pub fn get_powershell() -> Option<String> {
    use std::path::PathBuf;

    #[derive(Clone, Copy)]
    enum ProgramFiles {
        Native,
        Alternate,
    }

    fn find_pwsh_in_programfiles(
        program_files: ProgramFiles,
        channel: PwshChannel,
    ) -> Option<PathBuf> {
        let env_var = match program_files {
            ProgramFiles::Native => "ProgramFiles",
            #[cfg(target_pointer_width = "64")]
            ProgramFiles::Alternate => "ProgramFiles(x86)",
            #[cfg(target_pointer_width = "32")]
            ProgramFiles::Alternate => "ProgramW6432",
        };

        let install_base_dir = PathBuf::from(std::env::var_os(env_var)?).join("PowerShell");
        install_base_dir
            .read_dir()
            .ok()?
            .filter_map(Result::ok)
            .filter(|entry| matches!(entry.file_type(), Ok(ft) if ft.is_dir()))
            .filter_map(|entry| {
                let dir_name = entry.file_name();
                let dir_name = dir_name.to_string_lossy();

                let version = match channel {
                    PwshChannel::Stable => dir_name.parse::<u32>().ok()?,
                    PwshChannel::Preview => {
                        let dash_index = dir_name.find('-')?;
                        if &dir_name[dash_index + 1..] != "preview" {
                            return None;
                        };
                        dir_name[..dash_index].parse::<u32>().ok()?
                    }
                };

                let exe_path = entry.path().join("pwsh.exe");
                if exe_path.is_file() {
                    Some((version, exe_path))
                } else {
                    None
                }
            })
            .max_by_key(|(version, _)| *version)
            .map(|(_, path)| path)
    }

    fn find_pwsh_in_msix(channel: PwshChannel) -> Option<PathBuf> {
        let msix_app_dir =
            PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Microsoft\\WindowsApps");
        find_pwsh_msix_alias(&msix_app_dir, channel)
    }

    fn find_pwsh_in_scoop() -> Option<PathBuf> {
        // Scoop can be installed to a custom location; $SCOOP points at the
        // scoop root in that case and defaults to %USERPROFILE%\scoop otherwise.
        let scoop_dir = std::env::var_os("SCOOP").map(PathBuf::from).or_else(|| {
            std::env::var_os("USERPROFILE").map(|home| PathBuf::from(home).join("scoop"))
        })?;
        let pwsh_exe = scoop_dir.join("shims").join("pwsh.exe");
        pwsh_exe.is_file().then_some(pwsh_exe)
    }

    fn find_pwsh_in_dotnet_tools() -> Option<PathBuf> {
        let pwsh_exe =
            PathBuf::from(std::env::var_os("USERPROFILE")?).join(".dotnet\\tools\\pwsh.exe");
        pwsh_exe.is_file().then_some(pwsh_exe)
    }

    fn find_windows_powershell() -> Option<PathBuf> {
        let system_root = PathBuf::from(std::env::var_os("SystemRoot")?);
        let powershell = system_root.join("System32\\WindowsPowerShell\\v1.0\\powershell.exe");
        powershell.is_file().then_some(powershell)
    }

    static POWERSHELL: std::sync::LazyLock<Option<String>> = std::sync::LazyLock::new(|| {
        let locations = [
            || find_pwsh_in_programfiles(ProgramFiles::Native, PwshChannel::Stable),
            || find_pwsh_in_programfiles(ProgramFiles::Alternate, PwshChannel::Stable),
            || find_pwsh_in_msix(PwshChannel::Stable),
            || find_pwsh_in_programfiles(ProgramFiles::Native, PwshChannel::Preview),
            || find_pwsh_in_msix(PwshChannel::Preview),
            || find_pwsh_in_programfiles(ProgramFiles::Alternate, PwshChannel::Preview),
            || find_pwsh_in_scoop(),
            || find_pwsh_in_dotnet_tools(),
            || which::which_global("pwsh.exe").ok(),
            || which::which_global("powershell.exe").ok(),
            || find_windows_powershell(),
        ];

        locations
            .into_iter()
            .find_map(|f| f())
            .map(|p| p.to_string_lossy().trim().to_owned())
            .inspect(|shell| log::info!("Found powershell in: {}", shell))
    });

    (*POWERSHELL).clone()
}

pub fn get_windows_system_shell() -> String {
    static CMD: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
        log::warn!("Powershell not found, falling back to `cmd`");
        let system_root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
        std::path::PathBuf::from(system_root)
            .join("System32\\cmd.exe")
            .to_string_lossy()
            .into_owned()
    });
    get_powershell().unwrap_or_else(|| (*CMD).clone())
}
