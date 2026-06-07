mod linux;
mod macos;
mod windows;
mod wsl2;

use crate::config;

const UNIX_INSTALL_DIR_SUFFIX: &str = ".local/share/im-switch.zellij";

/// Subdirectory under the data dir where binaries are installed.
const INSTALL_SUBDIR: &str = "im-switch.zellij";

/// Filename of the native Linux client used on WSL2 fast path (no `.exe`).
pub const LINUX_CLIENT_FILENAME: &str = "im-switch";

/// Command (WSL2 only) that resolves the Windows-side data directory and prints
/// it as a WSL path. Prefers the Windows `%XDG_DATA_HOME%`, falls back to
/// `%LOCALAPPDATA%`, and converts the result with `wslpath -u`. See
/// `docs/wsl2-ipc-design.md` §6 in the im-switch repo.
///
/// `cmd.exe` is looked up on `PATH` first, then at the standard interop path —
/// zellij's `run_command` runs with a minimal `PATH` that may not include the
/// Windows interop directory. Only a real `X:\...` value is accepted; on failure
/// the command prints nothing so the caller can detect it.
pub fn win_data_dir_command() -> Vec<String> {
    vec![
        "sh".to_string(),
        "-c".to_string(),
        r#"get() { for c in cmd.exe /mnt/c/Windows/System32/cmd.exe; do v=$("$c" /c echo "$1" 2>/dev/null | tr -d '\r'); case "$v" in [A-Za-z]:\\*) printf '%s' "$v"; return;; esac; done; }; b=$(get %XDG_DATA_HOME%); [ -z "$b" ] && b=$(get %LOCALAPPDATA%); [ -n "$b" ] && wslpath -u "$b""#.to_string(),
    ]
}

/// Command (WSL2 fast path) that starts the Windows server daemon detached so it
/// outlives the launching shell, returning immediately. `setsid` (a new session)
/// is required — `nohup` does not keep a WSL interop process alive after the
/// shell exits.
pub fn start_daemon_command(server_path: &str) -> Vec<String> {
    vec![
        "sh".to_string(),
        "-c".to_string(),
        format!("setsid '{server_path}' serve >/dev/null 2>&1 </dev/null &"),
    ]
}

/// WSL2 fast-path primary command: forward `ime <arg>` to the daemon via the
/// native Linux client (`<client> --remote ime <arg>`). `arg` is `get` or an
/// IME value such as `on`/`off`.
pub fn wsl2_remote_command(client_path: &str, arg: &str) -> Vec<String> {
    vec![
        client_path.to_string(),
        "--remote".to_string(),
        "ime".to_string(),
        arg.to_string(),
    ]
}

/// WSL2 fast-path fallback: run the Windows server `.exe` directly AND restart
/// the daemon detached, in one self-contained command, so the daemon self-heals
/// without the caller orchestrating it. The daemon's output is discarded; only
/// the `ime <arg>` output reaches stdout (via `exec`), keeping `get` results
/// clean. `arg` is `get` or an IME value such as `on`/`off`.
pub fn wsl2_fallback_command(server_path: &str, arg: &str) -> Vec<String> {
    vec![
        "sh".to_string(),
        "-c".to_string(),
        format!(
            "setsid '{server_path}' serve >/dev/null 2>&1 </dev/null & exec '{server_path}' ime {arg}"
        ),
    ]
}

/// Build the Windows server executable path from the resolved data-dir base
/// (a WSL path like `/mnt/c/Users/<user>/.local/share`).
pub fn windows_server_path(data_dir_base: &str) -> Option<String> {
    let base = data_dir_base.trim().trim_end_matches('/');
    // Must be an absolute WSL path. Guards against `wslpath -u ""` returning
    // "." when resolution failed, which would yield a bogus relative path.
    if base.is_empty() || !base.starts_with('/') {
        return None;
    }
    Some(format!("{base}/{INSTALL_SUBDIR}/im-switch.exe"))
}

#[derive(Debug, Clone, PartialEq)]
pub enum Arch {
    X86_64,
    Aarch64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Platform {
    Linux(Arch),
    MacOS(Arch),
    Wsl2(Arch),
    Windows(Arch),
}

/// Result of attempting to resolve the install directory.
pub enum InstallDirResolution {
    /// Already resolved synchronously (e.g., from LOCALAPPDATA on Windows).
    Resolved(String),
    /// Need to run this command; pass stdout to `install_dir_from_output()`.
    NeedsCommand(Vec<String>),
}

impl Platform {
    /// Detect platform from `uname -sm` result.
    ///
    /// If `uname` succeeded, parses the output. On WSL2, `WSL_DISTRO_NAME`
    /// env var distinguishes it from native Linux.
    /// If `uname` failed (e.g., on native Windows), falls back to
    /// Windows-specific env var detection.
    pub fn detect_from_uname(exit_code: Option<i32>, stdout: &str) -> Option<Self> {
        if exit_code == Some(0) {
            if let Some(p) = Self::detect_uname(stdout) {
                return Some(p);
            }
        }
        Self::detect_windows_env()
    }

    pub fn download_target(&self) -> &str {
        match self {
            Platform::Linux(arch) => linux::download_target(arch),
            Platform::MacOS(arch) => macos::download_target(arch),
            Platform::Wsl2(arch) => wsl2::download_target(arch),
            Platform::Windows(arch) => windows::download_target(arch),
        }
    }

    pub fn cli_filename(&self) -> &str {
        match self {
            Platform::Linux(_) => linux::cli_filename(),
            Platform::MacOS(_) => macos::cli_filename(),
            Platform::Wsl2(_) => wsl2::cli_filename(),
            Platform::Windows(_) => windows::cli_filename(),
        }
    }

    /// Resolve the default IM value for non-base modes.
    ///
    /// - Linux/macOS: read from user config (`default_im`, `default_im_mac`)
    /// - Windows/WSL2: always `"off"` (IME is toggled, not named)
    pub fn resolve_default_im(
        &self,
        config: &std::collections::BTreeMap<String, String>,
    ) -> Option<String> {
        match self {
            Platform::Linux(_) => config::parse_default_im(config, linux::config_suffix()),
            Platform::MacOS(_) => config::parse_default_im(config, macos::config_suffix()),
            Platform::Wsl2(_) => Some(wsl2::default_im().to_string()),
            Platform::Windows(_) => Some(windows::default_im().to_string()),
        }
    }

    pub fn switch_command(&self, cli_path: &str, im_value: &str) -> Vec<String> {
        match self {
            Platform::Linux(_) => linux::switch_command(cli_path, im_value),
            Platform::MacOS(_) => macos::switch_command(cli_path, im_value),
            Platform::Wsl2(_) => wsl2::switch_command(cli_path, im_value),
            Platform::Windows(_) => windows::switch_command(cli_path, im_value),
        }
    }

    /// Build the command to query the current input method.
    pub fn get_command(&self, cli_path: &str) -> Vec<String> {
        match self {
            Platform::Linux(_) => linux::get_command(cli_path),
            Platform::MacOS(_) => macos::get_command(cli_path),
            Platform::Wsl2(_) => wsl2::get_command(cli_path),
            Platform::Windows(_) => windows::get_command(cli_path),
        }
    }

    /// Resolve the install directory.
    ///
    /// On Windows, returns `Resolved` immediately using `LOCALAPPDATA`.
    /// On Unix platforms, returns `NeedsCommand` to run `echo $HOME`.
    pub fn resolve_install_dir(&self) -> InstallDirResolution {
        match self {
            Platform::Windows(_) => {
                if let Ok(base) = std::env::var("LOCALAPPDATA") {
                    InstallDirResolution::Resolved(windows::install_dir(&base))
                } else {
                    // Fallback: should not happen on Windows
                    InstallDirResolution::NeedsCommand(home_command())
                }
            }
            _ => InstallDirResolution::NeedsCommand(home_command()),
        }
    }

    /// Build install directory from command output (the resolved home path).
    pub fn install_dir_from_output(&self, home: &str) -> Option<String> {
        let home = home.trim();
        if home.is_empty() {
            return None;
        }
        Some(format!("{}/{}", home, UNIX_INSTALL_DIR_SUFFIX))
    }

    /// Build the mkdir command for creating the install directory.
    ///
    /// - Unix: `mkdir -p <dir>`
    /// - Windows: `mkdir <dir>` (creates parent directories automatically)
    pub fn mkdir_command(&self, dir: &str) -> Vec<String> {
        match self {
            Platform::Windows(_) => vec!["mkdir".to_string(), dir.to_string()],
            _ => vec!["mkdir".to_string(), "-p".to_string(), dir.to_string()],
        }
    }

    /// Return the post-extract command (e.g., chmod), if any.
    ///
    /// Returns `None` on Windows where chmod is not needed.
    pub fn post_extract_command(&self, cli_path: &str) -> Option<Vec<String>> {
        match self {
            Platform::Windows(_) => None,
            _ => Some(vec![
                "chmod".to_string(),
                "+x".to_string(),
                cli_path.to_string(),
            ]),
        }
    }

    fn detect_uname(uname_output: &str) -> Option<Self> {
        let is_wsl2 = std::env::var("WSL_DISTRO_NAME").is_ok();
        let trimmed = uname_output.trim();
        let (os, arch_str) = trimmed.split_once(' ')?;
        let arch = parse_arch(arch_str)?;
        match os {
            "Linux" if is_wsl2 => Some(Platform::Wsl2(arch)),
            "Linux" => Some(Platform::Linux(arch)),
            "Darwin" => Some(Platform::MacOS(arch)),
            _ => None,
        }
    }

    fn detect_windows_env() -> Option<Self> {
        if std::env::var("OS").ok().as_deref() != Some("Windows_NT") {
            return None;
        }
        let arch_str = std::env::var("PROCESSOR_ARCHITECTURE").ok()?;
        let arch = match arch_str.as_str() {
            "AMD64" => Arch::X86_64,
            "ARM64" => Arch::Aarch64,
            _ => return None,
        };
        Some(Platform::Windows(arch))
    }
}

fn home_command() -> Vec<String> {
    vec![
        "sh".to_string(),
        "-c".to_string(),
        "echo $HOME".to_string(),
    ]
}

fn parse_arch(s: &str) -> Option<Arch> {
    match s {
        "x86_64" => Some(Arch::X86_64),
        "aarch64" | "arm64" => Some(Arch::Aarch64),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Note: detect_uname() depends on WSL_DISTRO_NAME env var at runtime.
    // These tests assume non-WSL2 environment.

    #[test]
    fn test_detect_linux_x86_64() {
        if std::env::var("WSL_DISTRO_NAME").is_ok() {
            return;
        }
        assert_eq!(
            Platform::detect_from_uname(Some(0), "Linux x86_64"),
            Some(Platform::Linux(Arch::X86_64))
        );
    }

    #[test]
    fn test_detect_linux_aarch64() {
        if std::env::var("WSL_DISTRO_NAME").is_ok() {
            return;
        }
        assert_eq!(
            Platform::detect_from_uname(Some(0), "Linux aarch64"),
            Some(Platform::Linux(Arch::Aarch64))
        );
    }

    #[test]
    fn test_detect_macos_x86_64() {
        assert_eq!(
            Platform::detect_from_uname(Some(0), "Darwin x86_64"),
            Some(Platform::MacOS(Arch::X86_64))
        );
    }

    #[test]
    fn test_detect_macos_arm64() {
        assert_eq!(
            Platform::detect_from_uname(Some(0), "Darwin arm64"),
            Some(Platform::MacOS(Arch::Aarch64))
        );
    }

    #[test]
    fn test_detect_trailing_newline() {
        if std::env::var("WSL_DISTRO_NAME").is_ok() {
            return;
        }
        assert_eq!(
            Platform::detect_from_uname(Some(0), "Linux x86_64\n"),
            Some(Platform::Linux(Arch::X86_64))
        );
    }

    #[test]
    fn test_detect_unsupported() {
        // On non-Windows, both uname parse and Windows env detection fail
        if std::env::var("OS").ok().as_deref() == Some("Windows_NT") {
            return;
        }
        assert_eq!(Platform::detect_from_uname(Some(0), "FreeBSD amd64"), None);
        assert_eq!(Platform::detect_from_uname(Some(1), ""), None);
    }

    #[test]
    fn test_download_targets() {
        assert_eq!(
            Platform::Linux(Arch::X86_64).download_target(),
            "x86_64-unknown-linux-musl"
        );
        assert_eq!(
            Platform::Linux(Arch::Aarch64).download_target(),
            "aarch64-unknown-linux-musl"
        );
        assert_eq!(
            Platform::MacOS(Arch::X86_64).download_target(),
            "x86_64-apple-darwin"
        );
        assert_eq!(
            Platform::MacOS(Arch::Aarch64).download_target(),
            "aarch64-apple-darwin"
        );
        assert_eq!(
            Platform::Wsl2(Arch::X86_64).download_target(),
            "x86_64-pc-windows-msvc"
        );
        assert_eq!(
            Platform::Windows(Arch::X86_64).download_target(),
            "x86_64-pc-windows-msvc"
        );
        assert_eq!(
            Platform::Windows(Arch::Aarch64).download_target(),
            "aarch64-pc-windows-msvc"
        );
    }

    #[test]
    fn test_cli_filenames() {
        assert_eq!(Platform::Linux(Arch::X86_64).cli_filename(), "im-switch");
        assert_eq!(Platform::MacOS(Arch::Aarch64).cli_filename(), "im-switch");
        assert_eq!(
            Platform::Wsl2(Arch::X86_64).cli_filename(),
            "im-switch.exe"
        );
        assert_eq!(
            Platform::Windows(Arch::X86_64).cli_filename(),
            "im-switch.exe"
        );
    }

    #[test]
    fn test_resolve_default_im() {
        let mut config = std::collections::BTreeMap::new();
        config.insert("default_im".to_string(), "keyboard-us".to_string());
        config.insert(
            "default_im_mac".to_string(),
            "com.apple.keylayout.ABC".to_string(),
        );

        assert_eq!(
            Platform::Linux(Arch::X86_64).resolve_default_im(&config),
            Some("keyboard-us".to_string())
        );
        assert_eq!(
            Platform::MacOS(Arch::Aarch64).resolve_default_im(&config),
            Some("com.apple.keylayout.ABC".to_string())
        );
        // Windows/WSL2 always return "off" regardless of config
        assert_eq!(
            Platform::Wsl2(Arch::X86_64).resolve_default_im(&config),
            Some("off".to_string())
        );
        assert_eq!(
            Platform::Windows(Arch::X86_64).resolve_default_im(&config),
            Some("off".to_string())
        );
        // Linux without config returns None
        assert_eq!(
            Platform::Linux(Arch::X86_64).resolve_default_im(&std::collections::BTreeMap::new()),
            None
        );
    }

    #[test]
    fn test_switch_commands() {
        assert_eq!(
            Platform::Linux(Arch::X86_64).switch_command("/path/im-switch", "keyboard-us"),
            vec!["/path/im-switch", "set", "keyboard-us"]
        );
        assert_eq!(
            Platform::MacOS(Arch::Aarch64)
                .switch_command("/path/im-switch", "com.apple.keylayout.ABC"),
            vec!["/path/im-switch", "set", "com.apple.keylayout.ABC"]
        );
        assert_eq!(
            Platform::Wsl2(Arch::X86_64).switch_command("/path/im-switch.exe", "off"),
            vec!["/path/im-switch.exe", "ime", "off"]
        );
        assert_eq!(
            Platform::Windows(Arch::X86_64).switch_command("/path/im-switch.exe", "off"),
            vec!["/path/im-switch.exe", "ime", "off"]
        );
    }

    #[test]
    fn test_install_dir_from_output() {
        let linux = Platform::Linux(Arch::X86_64);
        assert_eq!(
            linux.install_dir_from_output("/home/user"),
            Some("/home/user/.local/share/im-switch.zellij".to_string())
        );
        assert_eq!(
            linux.install_dir_from_output("/home/user\n"),
            Some("/home/user/.local/share/im-switch.zellij".to_string())
        );
        assert_eq!(linux.install_dir_from_output(""), None);
        assert_eq!(linux.install_dir_from_output("  \n"), None);
    }

    #[test]
    fn test_mkdir_command() {
        assert_eq!(
            Platform::Linux(Arch::X86_64).mkdir_command("/path/to/dir"),
            vec!["mkdir", "-p", "/path/to/dir"]
        );
        assert_eq!(
            Platform::Windows(Arch::X86_64).mkdir_command("C:/path/to/dir"),
            vec!["mkdir", "C:/path/to/dir"]
        );
    }

    #[test]
    fn test_get_commands() {
        assert_eq!(
            Platform::Linux(Arch::X86_64).get_command("/path/im-switch"),
            vec!["/path/im-switch", "get"]
        );
        assert_eq!(
            Platform::MacOS(Arch::Aarch64).get_command("/path/im-switch"),
            vec!["/path/im-switch", "get"]
        );
        assert_eq!(
            Platform::Wsl2(Arch::X86_64).get_command("/path/im-switch.exe"),
            vec!["/path/im-switch.exe", "ime", "get"]
        );
        assert_eq!(
            Platform::Windows(Arch::X86_64).get_command("/path/im-switch.exe"),
            vec!["/path/im-switch.exe", "ime", "get"]
        );
    }

    #[test]
    fn test_windows_server_path() {
        assert_eq!(
            windows_server_path("/mnt/c/Users/me/.local/share"),
            Some("/mnt/c/Users/me/.local/share/im-switch.zellij/im-switch.exe".to_string())
        );
        // Trailing newline/slash are trimmed.
        assert_eq!(
            windows_server_path("/mnt/c/Users/me/AppData/Local/\n"),
            Some("/mnt/c/Users/me/AppData/Local/im-switch.zellij/im-switch.exe".to_string())
        );
        assert_eq!(windows_server_path(""), None);
        assert_eq!(windows_server_path("  \n"), None);
        // Non-absolute (e.g. `wslpath -u ""` -> ".") is rejected.
        assert_eq!(windows_server_path("."), None);
        assert_eq!(windows_server_path("relative/path"), None);
    }

    #[test]
    fn test_post_extract_command() {
        assert_eq!(
            Platform::Linux(Arch::X86_64).post_extract_command("/path/im-switch"),
            Some(vec![
                "chmod".to_string(),
                "+x".to_string(),
                "/path/im-switch".to_string()
            ])
        );
        assert_eq!(
            Platform::Windows(Arch::X86_64).post_extract_command("/path/im-switch.exe"),
            None
        );
    }
}
