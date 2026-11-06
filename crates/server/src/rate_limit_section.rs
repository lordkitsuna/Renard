//! The `[rate_limit]` section of the server config.

use std::time::Duration;

use extractor::RateLimitConfig;

/// Outbound rate limit settings; durations in integer seconds.
#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RateLimitSection {
    /// Steady-state outbound requests per second.
    pub requests_per_second: u32,
    /// Extra requests allowed in a burst on top of the steady rate.
    pub burst: u32,
    /// Maximum concurrent outbound requests.
    pub max_concurrent: usize,
    /// First breaker backoff after a throttle error.
    pub backoff_initial_secs: u64,
    /// Upper bound for the breaker backoff (doubling is capped here).
    pub backoff_max_secs: u64,
}

impl Default for RateLimitSection {
    fn default() -> Self {
        Self {
            requests_per_second: 3,
            burst: 10,
            max_concurrent: 6,
            backoff_initial_secs: 30,
            backoff_max_secs: 15 * 60,
        }
    }
}

impl RateLimitSection {
    /// The runtime rate limit config these settings describe.
    pub fn to_rate_config(&self) -> RateLimitConfig {
        RateLimitConfig {
            requests_per_second: self.requests_per_second,
            burst: self.burst,
            max_concurrent: self.max_concurrent,
            backoff_initial: Duration::from_secs(self.backoff_initial_secs),
            backoff_max: Duration::from_secs(self.backoff_max_secs),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server_config::ServerConfig;

    #[test]
    fn rate_limit_section_defaults_match_runtime_defaults() {
        let config: ServerConfig = toml::from_str("").expect("empty file parses");
        let actual = config.rate_limit.to_rate_config();
        let expected = RateLimitConfig::default();
        assert_eq!(actual.requests_per_second, expected.requests_per_second);
        assert_eq!(actual.burst, expected.burst);
        assert_eq!(actual.max_concurrent, expected.max_concurrent);
        assert_eq!(actual.backoff_initial, expected.backoff_initial);
        assert_eq!(actual.backoff_max, expected.backoff_max);
    }

    #[test]
    fn rate_limit_section_overrides_parse() {
        let config: ServerConfig =
            toml::from_str("[rate_limit]\nrequests_per_second = 1\nbackoff_max_secs = 60\n")
                .expect("parses");
        assert_eq!(
            config.rate_limit.to_rate_config().requests_per_second,
            1,
            "overridden rate parses"
        );
        assert_eq!(
            config.rate_limit.to_rate_config().backoff_max,
            Duration::from_secs(60),
            "overridden backoff converts to a Duration"
        );
        assert_eq!(
            config.rate_limit.to_rate_config().burst,
            RateLimitConfig::default().burst,
            "untouched fields keep their defaults"
        );
    }

    #[test]
    fn unknown_rate_limit_key_is_an_error() {
        let result: Result<ServerConfig, _> = toml::from_str("[rate_limit]\nper_second = 1\n");
        assert!(
            result.is_err(),
            "deny_unknown_fields rejects unknown rate limit keys"
        );
    }
}
