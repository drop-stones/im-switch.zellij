use crate::platform::{self, Platform};

/// A command to run for an IME operation, plus an optional `fallback` to run if
/// the primary fails with a transport error (the daemon being unreachable).
///
/// The fallback (when present) is fully self-contained — for the WSL2 fast path
/// it both performs the operation directly and restarts the daemon — so the
/// caller only needs a generic "run fallback on transport failure" mechanism
/// and never has to know what the fallback does.
pub struct ImeCommand {
    pub primary: Vec<String>,
    pub fallback: Option<Vec<String>>,
}

impl ImeCommand {
    fn direct(primary: Vec<String>) -> Self {
        Self {
            primary,
            fallback: None,
        }
    }
}

/// How IME get/set is actually executed, resolved once setup is complete.
///
/// This is where platform-specific execution lives, keeping the strategy logic
/// in `main.rs` platform-agnostic.
pub enum Backend {
    /// Run the platform CLI binary directly (Linux/macOS/Windows, and WSL2 when
    /// the fast path is not used).
    Direct { platform: Platform, cli_path: String },
    /// User-provided get/set commands (Linux override).
    Custom { get: Vec<String>, set: Vec<String> },
    /// WSL2 fast path: forward over the loopback daemon, falling back to the
    /// Windows server `.exe` (which also restarts the daemon) if unreachable.
    Wsl2Fast {
        client_path: String,
        server_path: String,
    },
}

impl Backend {
    /// Command to read the current IME (used by the Restore strategy's capture).
    pub fn read_im(&self) -> ImeCommand {
        match self {
            Backend::Direct { platform, cli_path } => {
                ImeCommand::direct(platform.get_command(cli_path))
            }
            Backend::Custom { get, .. } => ImeCommand::direct(get.clone()),
            Backend::Wsl2Fast {
                client_path,
                server_path,
            } => ImeCommand {
                primary: platform::wsl2_remote_command(client_path, "get"),
                fallback: Some(platform::wsl2_fallback_command(server_path, "get")),
            },
        }
    }

    /// Command to set the IME to `value`.
    pub fn apply_im(&self, value: &str) -> ImeCommand {
        match self {
            Backend::Direct { platform, cli_path } => {
                ImeCommand::direct(platform.switch_command(cli_path, value))
            }
            Backend::Custom { set, .. } => {
                let mut primary = set.clone();
                primary.push(value.to_string());
                ImeCommand::direct(primary)
            }
            Backend::Wsl2Fast {
                client_path,
                server_path,
            } => ImeCommand {
                primary: platform::wsl2_remote_command(client_path, value),
                fallback: Some(platform::wsl2_fallback_command(server_path, value)),
            },
        }
    }

    /// One-time command to run when the backend becomes ready (WSL2 pre-warms
    /// the daemon); `None` for backends that need no warm-up.
    pub fn warmup(&self) -> Option<Vec<String>> {
        match self {
            Backend::Wsl2Fast { server_path, .. } => {
                Some(platform::start_daemon_command(server_path))
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::Arch;

    #[test]
    fn direct_has_no_fallback() {
        let b = Backend::Direct {
            platform: Platform::Linux(Arch::X86_64),
            cli_path: "/p/im-switch".to_string(),
        };
        let get = b.read_im();
        assert_eq!(get.primary, vec!["/p/im-switch", "get"]);
        assert!(get.fallback.is_none());
        let set = b.apply_im("keyboard-us");
        assert_eq!(set.primary, vec!["/p/im-switch", "set", "keyboard-us"]);
        assert!(set.fallback.is_none());
        assert!(b.warmup().is_none());
    }

    #[test]
    fn custom_appends_value_on_set() {
        let b = Backend::Custom {
            get: vec!["fcitx5-remote".to_string(), "-n".to_string()],
            set: vec!["fcitx5-remote".to_string(), "-s".to_string()],
        };
        assert_eq!(b.read_im().primary, vec!["fcitx5-remote", "-n"]);
        assert_eq!(
            b.apply_im("mozc").primary,
            vec!["fcitx5-remote", "-s", "mozc"]
        );
        assert!(b.apply_im("mozc").fallback.is_none());
        assert!(b.warmup().is_none());
    }

    #[test]
    fn wsl2_fast_uses_remote_with_fallback() {
        let b = Backend::Wsl2Fast {
            client_path: "/c/im-switch".to_string(),
            server_path: "/mnt/c/s/im-switch.exe".to_string(),
        };
        let set = b.apply_im("off");
        assert_eq!(set.primary, vec!["/c/im-switch", "--remote", "ime", "off"]);
        let fb = set.fallback.expect("fast path has a fallback");
        assert_eq!(fb[0], "sh");
        assert!(fb[2].contains("setsid '/mnt/c/s/im-switch.exe' serve"));
        assert!(fb[2].contains("exec '/mnt/c/s/im-switch.exe' ime off"));
        assert!(b.warmup().is_some());

        let get = b.read_im();
        assert_eq!(get.primary, vec!["/c/im-switch", "--remote", "ime", "get"]);
        assert!(get.fallback.unwrap()[2].contains("ime get"));
    }
}
