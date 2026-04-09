use std::collections::BTreeMap;

const CONFIG_KEY_PREFIX: &str = "default_im";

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
}
