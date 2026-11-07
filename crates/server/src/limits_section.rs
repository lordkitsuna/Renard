//! The `[limits]` section of the server config.

use api::LimitsConfig;

/// The `[limits]` section of the server config: the inbound per-IP rate
/// limits on the public API, strictest on the search routes.
#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LimitsSection {
    /// Whether the inbound limits are enforced at all.
    pub enabled: bool,
    /// Sustained requests per second per client, non-search routes.
    pub general_per_second: u32,
    /// Burst allowance above the sustained rate, non-search routes.
    pub general_burst: u32,
    /// Sustained requests per second per client, the search routes
    /// (`/search`, `/nextpage/search`, `/suggestions`).
    pub search_per_second: u32,
    /// Burst allowance above the sustained rate, the search routes.
    pub search_burst: u32,
    /// Whether `X-Forwarded-For` / `X-Real-IP` name the client (behind a
    /// reverse proxy).
    pub trust_forwarded_for: bool,
}

impl Default for LimitsSection {
    fn default() -> Self {
        Self {
            enabled: true,
            general_per_second: 30,
            general_burst: 120,
            search_per_second: 5,
            search_burst: 20,
            trust_forwarded_for: false,
        }
    }
}

impl LimitsSection {
    /// The runtime limits the public API enforces per client.
    pub fn to_limits_config(&self) -> LimitsConfig {
        LimitsConfig {
            enabled: self.enabled,
            general_per_second: self.general_per_second,
            general_burst: self.general_burst,
            search_per_second: self.search_per_second,
            search_burst: self.search_burst,
            trust_forwarded_for: self.trust_forwarded_for,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server_config::ServerConfig;

    #[test]
    fn limits_section_defaults_match_runtime_defaults() {
        let config: ServerConfig = toml::from_str("").expect("empty file parses");
        let actual = config.limits.to_limits_config();
        let expected = LimitsConfig::default();
        assert_eq!(actual.enabled, expected.enabled);
        assert_eq!(actual.general_per_second, expected.general_per_second);
        assert_eq!(actual.general_burst, expected.general_burst);
        assert_eq!(actual.search_per_second, expected.search_per_second);
        assert_eq!(actual.search_burst, expected.search_burst);
        assert_eq!(actual.trust_forwarded_for, expected.trust_forwarded_for);
    }

    #[test]
    fn limits_section_overrides_parse() {
        let config: ServerConfig = toml::from_str(
            "[limits]\nenabled = false\nsearch_per_second = 1\nsearch_burst = 2\n\
             trust_forwarded_for = true\n",
        )
        .expect("parses");
        assert!(!config.limits.to_limits_config().enabled, "disabled parses");
        assert_eq!(
            config.limits.to_limits_config().search_per_second,
            1,
            "overridden rate parses"
        );
        assert_eq!(
            config.limits.to_limits_config().search_burst,
            2,
            "overridden burst parses"
        );
        assert!(
            config.limits.to_limits_config().trust_forwarded_for,
            "overridden trust flag parses"
        );
        assert_eq!(
            config.limits.to_limits_config().general_burst,
            LimitsConfig::default().general_burst,
            "untouched fields keep their defaults"
        );
    }

    #[test]
    fn unknown_limits_key_is_an_error() {
        let result: Result<ServerConfig, _> = toml::from_str("[limits]\nper_second = 1\n");
        assert!(
            result.is_err(),
            "deny_unknown_fields rejects unknown limits keys"
        );
    }
}
