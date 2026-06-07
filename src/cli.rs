use std::collections::BTreeMap;

pub const CMD_KEY: &str = "im_switch_cmd";

pub const CMD_DETECT_PLATFORM: &str = "detect_platform";
pub const CMD_RESOLVE_HOME: &str = "resolve_home";
pub const CMD_RESOLVE_WIN_DATA_DIR: &str = "resolve_win_data_dir";
pub const CMD_CHECK_VERSION: &str = "check_version";
pub const CMD_MKDIR: &str = "mkdir";
pub const CMD_DOWNLOAD: &str = "download";
pub const CMD_EXTRACT: &str = "extract";
pub const CMD_CHMOD: &str = "chmod";
pub const CMD_SWITCH_IM: &str = "switch_im";
pub const CMD_GET_IM: &str = "get_im";
pub const CMD_START_DAEMON: &str = "start_daemon";

pub const REQUIRED_CLI_VERSION: &str = "0.1.1";

/// Context-map key marking an IME command as a fallback retry, so a second
/// transport failure does not loop back into another fallback.
pub const CMD_FALLBACK_KEY: &str = "fallback";

/// Exit code the `--remote` client returns on transport failure (daemon
/// unreachable). Mirrors `EXIT_TRANSPORT` in the im-switch crate's client.
pub const EXIT_TRANSPORT: i32 = 2;

/// Decide whether a fast-path IME command result warrants falling back to the
/// direct `.exe`.
///
/// Only a transport failure (exit 2 = daemon unreachable) from a non-fallback
/// fast-path command qualifies. This makes the `--remote` call double as its
/// own reachability probe: no separate probe step is needed.
pub fn wants_fallback(is_fast_path: bool, exit_code: Option<i32>, already_fallback: bool) -> bool {
    is_fast_path && exit_code == Some(EXIT_TRANSPORT) && !already_fallback
}

/// Create a context BTreeMap for run_command.
pub fn make_context(cmd: &str) -> BTreeMap<String, String> {
    let mut ctx = BTreeMap::new();
    ctx.insert(CMD_KEY.to_string(), cmd.to_string());
    ctx
}

/// Build the download URL for a given target triple and version.
pub fn download_url(target: &str, version: &str) -> String {
    format!(
        "https://github.com/drop-stones/im-switch/releases/download/v{}/im-switch-{}.tar.gz",
        version, target
    )
}

/// Parse CLI version from `im-switch --version` output.
///
/// Expected format: "im-switch 0.1.0" or "im-switch 0.1.0\n"
pub fn parse_cli_version(stdout: &[u8]) -> Option<(u32, u32, u32)> {
    let s = std::str::from_utf8(stdout).ok()?.trim();
    let version_str = s.split_whitespace().nth(1)?;
    parse_semver(version_str)
}

fn parse_semver(s: &str) -> Option<(u32, u32, u32)> {
    let parts: Vec<&str> = s.split('.').collect();
    if parts.len() != 3 {
        return None;
    }
    Some((
        parts[0].parse().ok()?,
        parts[1].parse().ok()?,
        parts[2].parse().ok()?,
    ))
}

/// Check if installed version satisfies the required version.
pub fn version_satisfies(installed: (u32, u32, u32), required: &str) -> bool {
    let Some(req) = parse_semver(required) else {
        return false;
    };
    installed >= req
}

/// CLI setup state machine phases.
///
/// Flow (Unix):
/// ```text
/// Idle → DetectingPlatform → ResolvingHome → CheckingVersion
///   → [CreatingDirectory → Downloading → Extracting → SettingPermissions]
///   → Ready
/// ```
///
/// Flow (Windows): ResolvingHome is skipped (resolved from env var synchronously).
/// SettingPermissions (chmod) is also skipped.
#[derive(Debug, Default, PartialEq)]
pub enum CliSetupPhase {
    #[default]
    Idle,
    DetectingPlatform,
    ResolvingHome,
    ResolvingWinDataDir,
    CheckingVersion,
    CreatingDirectory,
    Downloading,
    Extracting,
    SettingPermissions,
    Ready,
    Failed,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_cli_version() {
        assert_eq!(parse_cli_version(b"im-switch 0.1.0"), Some((0, 1, 0)));
        assert_eq!(parse_cli_version(b"im-switch 0.1.0\n"), Some((0, 1, 0)));
        assert_eq!(parse_cli_version(b"im-switch 1.2.3"), Some((1, 2, 3)));
        assert_eq!(parse_cli_version(b""), None);
        assert_eq!(parse_cli_version(b"garbage"), None);
    }

    #[test]
    fn test_version_satisfies() {
        assert!(version_satisfies((0, 1, 0), "0.1.0"));
        assert!(version_satisfies((0, 2, 0), "0.1.0"));
        assert!(version_satisfies((1, 0, 0), "0.1.0"));
        assert!(!version_satisfies((0, 0, 9), "0.1.0"));
    }

    #[test]
    fn test_download_url() {
        assert_eq!(
            download_url("x86_64-unknown-linux-gnu", "0.1.1"),
            "https://github.com/drop-stones/im-switch/releases/download/v0.1.1/im-switch-x86_64-unknown-linux-gnu.tar.gz"
        );
        assert_eq!(
            download_url("x86_64-pc-windows-msvc", "0.1.1"),
            "https://github.com/drop-stones/im-switch/releases/download/v0.1.1/im-switch-x86_64-pc-windows-msvc.tar.gz"
        );
    }

    #[test]
    fn test_make_context() {
        let ctx = make_context("check_version");
        assert_eq!(ctx.get(CMD_KEY), Some(&"check_version".to_string()));
    }

    #[test]
    fn test_wants_fallback() {
        // Transport failure on a fast-path command: fall back.
        assert!(wants_fallback(true, Some(2), false));
        // Already a fallback retry: do not loop.
        assert!(!wants_fallback(true, Some(2), true));
        // Not fast path: never fall back.
        assert!(!wants_fallback(false, Some(2), false));
        // Other exit codes are real results, not transport failures.
        assert!(!wants_fallback(true, Some(0), false));
        assert!(!wants_fallback(true, Some(1), false));
        assert!(!wants_fallback(true, None, false));
    }
}
