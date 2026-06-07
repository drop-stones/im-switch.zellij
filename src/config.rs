use std::collections::BTreeMap;

const CONFIG_KEY_PREFIX: &str = "default_im";
const CONFIG_KEY_STRATEGY: &str = "strategy";
const CONFIG_KEY_GET_IM_CMD: &str = "get_im_command";
const CONFIG_KEY_SET_IM_CMD: &str = "set_im_command";
const CONFIG_KEY_WSL2_SERVER: &str = "wsl2_server";

/// Switching strategy for input method changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Strategy {
    /// Always switch to `default_im` when leaving the base mode.
    Fixed,
    /// Capture the current IM when leaving the base mode and restore it on return.
    /// Also tracks per-pane IM state to restore on pane focus changes.
    Restore,
}

impl Default for Strategy {
    fn default() -> Self {
        Self::Restore
    }
}

/// Parse the default IM value from plugin configuration.
///
/// Looks up the platform-specific key based on suffix:
/// - `""` (Linux): `default_im`
/// - `"_mac"` (macOS): `default_im_mac`
pub fn parse_default_im(config: &BTreeMap<String, String>, suffix: &str) -> Option<String> {
    let key = format!("{}{}", CONFIG_KEY_PREFIX, suffix);
    config.get(&key).cloned()
}

/// Parse custom IM commands from plugin configuration.
///
/// Both `get_im_command` and `set_im_command` must be present;
/// if either is missing, returns `None` (silently ignored).
///
/// Commands are split by whitespace into argument vectors.
/// `set_im_command` will have the IM name appended as the last argument at runtime.
pub fn parse_custom_commands(
    config: &BTreeMap<String, String>,
) -> Option<(Vec<String>, Vec<String>)> {
    let get_cmd = config.get(CONFIG_KEY_GET_IM_CMD)?;
    let set_cmd = config.get(CONFIG_KEY_SET_IM_CMD)?;
    let get_args: Vec<String> = get_cmd.split_whitespace().map(String::from).collect();
    let set_args: Vec<String> = set_cmd.split_whitespace().map(String::from).collect();
    if get_args.is_empty() || set_args.is_empty() {
        return None;
    }
    Some((get_args, set_args))
}

/// Parse the switching strategy from plugin configuration.
///
/// Defaults to `Strategy::Restore` when unset or unrecognized.
pub fn parse_strategy(config: &BTreeMap<String, String>) -> Strategy {
    match config.get(CONFIG_KEY_STRATEGY).map(|s| s.as_str()) {
        Some("fixed") => Strategy::Fixed,
        _ => Strategy::Restore,
    }
}

/// Parse whether the WSL2 IPC fast path (loopback daemon) is opted into.
///
/// Only meaningful on WSL2 with mirrored networking; the plugin still verifies
/// reachability at runtime and falls back to direct invocation if unavailable.
/// Defaults to `false` (disabled) when unset or not exactly `"true"`.
pub fn parse_wsl2_server(config: &BTreeMap<String, String>) -> bool {
    config.get(CONFIG_KEY_WSL2_SERVER).map(|s| s.as_str()) == Some("true")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_config() -> BTreeMap<String, String> {
        let mut config = BTreeMap::new();
        config.insert("default_im".to_string(), "keyboard-us".to_string());
        config.insert(
            "default_im_mac".to_string(),
            "com.apple.keylayout.ABC".to_string(),
        );
        config
    }

    #[test]
    fn test_parse_linux() {
        let config = make_config();
        assert_eq!(
            parse_default_im(&config, ""),
            Some("keyboard-us".to_string())
        );
    }

    #[test]
    fn test_parse_mac() {
        let config = make_config();
        assert_eq!(
            parse_default_im(&config, "_mac"),
            Some("com.apple.keylayout.ABC".to_string())
        );
    }

    #[test]
    fn test_parse_missing() {
        let config = BTreeMap::new();
        assert_eq!(parse_default_im(&config, ""), None);
    }

    #[test]
    fn test_parse_strategy_default() {
        let config = BTreeMap::new();
        assert_eq!(parse_strategy(&config), Strategy::Restore);
    }

    #[test]
    fn test_parse_strategy_fixed() {
        let mut config = BTreeMap::new();
        config.insert("strategy".to_string(), "fixed".to_string());
        assert_eq!(parse_strategy(&config), Strategy::Fixed);
    }

    #[test]
    fn test_parse_strategy_restore() {
        let mut config = BTreeMap::new();
        config.insert("strategy".to_string(), "restore".to_string());
        assert_eq!(parse_strategy(&config), Strategy::Restore);
    }

    #[test]
    fn test_parse_strategy_unknown_defaults_to_restore() {
        let mut config = BTreeMap::new();
        config.insert("strategy".to_string(), "nonsense".to_string());
        assert_eq!(parse_strategy(&config), Strategy::Restore);
    }

    #[test]
    fn test_parse_custom_commands_both_present() {
        let mut config = BTreeMap::new();
        config.insert("get_im_command".to_string(), "fcitx5-remote -n".to_string());
        config.insert("set_im_command".to_string(), "fcitx5-remote -s".to_string());
        let result = parse_custom_commands(&config);
        assert_eq!(
            result,
            Some((
                vec!["fcitx5-remote".to_string(), "-n".to_string()],
                vec!["fcitx5-remote".to_string(), "-s".to_string()],
            ))
        );
    }

    #[test]
    fn test_parse_custom_commands_only_get() {
        let mut config = BTreeMap::new();
        config.insert("get_im_command".to_string(), "fcitx5-remote -n".to_string());
        assert_eq!(parse_custom_commands(&config), None);
    }

    #[test]
    fn test_parse_custom_commands_only_set() {
        let mut config = BTreeMap::new();
        config.insert("set_im_command".to_string(), "fcitx5-remote -s".to_string());
        assert_eq!(parse_custom_commands(&config), None);
    }

    #[test]
    fn test_parse_custom_commands_neither() {
        let config = BTreeMap::new();
        assert_eq!(parse_custom_commands(&config), None);
    }

    #[test]
    fn test_parse_custom_commands_empty_values() {
        let mut config = BTreeMap::new();
        config.insert("get_im_command".to_string(), "".to_string());
        config.insert("set_im_command".to_string(), "fcitx5-remote -s".to_string());
        assert_eq!(parse_custom_commands(&config), None);
    }

    #[test]
    fn test_parse_wsl2_server_default_false() {
        let config = BTreeMap::new();
        assert!(!parse_wsl2_server(&config));
    }

    #[test]
    fn test_parse_wsl2_server_true() {
        let mut config = BTreeMap::new();
        config.insert("wsl2_server".to_string(), "true".to_string());
        assert!(parse_wsl2_server(&config));
    }

    #[test]
    fn test_parse_wsl2_server_false() {
        let mut config = BTreeMap::new();
        config.insert("wsl2_server".to_string(), "false".to_string());
        assert!(!parse_wsl2_server(&config));
    }

    #[test]
    fn test_parse_wsl2_server_unrecognized_is_false() {
        let mut config = BTreeMap::new();
        config.insert("wsl2_server".to_string(), "yes".to_string());
        assert!(!parse_wsl2_server(&config));
    }
}
