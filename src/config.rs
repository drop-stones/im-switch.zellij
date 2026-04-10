use std::collections::BTreeMap;

const CONFIG_KEY_PREFIX: &str = "default_im";
const CONFIG_KEY_STRATEGY: &str = "strategy";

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
/// - `"_windows"` (Windows/WSL2): `default_im_windows`
pub fn parse_default_im(config: &BTreeMap<String, String>, suffix: &str) -> Option<String> {
    let key = format!("{}{}", CONFIG_KEY_PREFIX, suffix);
    config.get(&key).cloned()
}

/// Parse the switching strategy from plugin configuration.
///
/// Defaults to `Strategy::Fixed` when unset or unrecognized.
pub fn parse_strategy(config: &BTreeMap<String, String>) -> Strategy {
    match config.get(CONFIG_KEY_STRATEGY).map(|s| s.as_str()) {
        Some("fixed") => Strategy::Fixed,
        _ => Strategy::Restore,
    }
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
        config.insert("default_im_windows".to_string(), "disable".to_string());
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
    fn test_parse_windows() {
        let config = make_config();
        assert_eq!(
            parse_default_im(&config, "_windows"),
            Some("disable".to_string())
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
}
