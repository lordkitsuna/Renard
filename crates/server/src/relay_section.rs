//! The `[relay]` section of the server config.

use std::time::Duration;

use relay::RelayConfig;

/// SponsorBlock/DeArrow relay settings; durations in integer seconds.
#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RelaySection {
    /// SponsorBlock/DeArrow servers, tried in order on failure.
    pub sponsorblock_servers: Vec<String>,
    /// TTL for both relay caches.
    pub cache_ttl_secs: u64,
    /// Maximum entries in each cache.
    pub max_entries: u64,
    /// Maximum video ids per DeArrow request; routes chunk to this.
    pub max_dearrow_ids: usize,
    /// Base URL of the Return YouTube Dislike API.
    pub ryd_url: String,
    /// Whether the RYD rating lookup may run at all.
    pub ryd_enabled: bool,
    /// Maximum time to wait for the RYD rating, in milliseconds.
    pub ryd_timeout_ms: u64,
}

impl Default for RelaySection {
    fn default() -> Self {
        Self {
            sponsorblock_servers: default_sponsorblock_servers(),
            cache_ttl_secs: 60 * 60,
            max_entries: 10_000,
            max_dearrow_ids: 50,
            ryd_url: "https://returnyoutubedislikeapi.com".to_string(),
            ryd_enabled: true,
            ryd_timeout_ms: 3000,
        }
    }
}

fn default_sponsorblock_servers() -> Vec<String> {
    vec![
        "https://sponsor.ajay.app".to_string(),
        "https://sponsorblock.kavin.rocks".to_string(),
    ]
}

impl RelaySection {
    /// The runtime relay config these settings describe.
    pub fn to_relay_config(&self) -> RelayConfig {
        RelayConfig {
            sponsorblock_servers: self.sponsorblock_servers.clone(),
            cache_ttl: Duration::from_secs(self.cache_ttl_secs),
            max_entries: self.max_entries,
            max_dearrow_ids: self.max_dearrow_ids,
            ryd_url: self.ryd_url.clone(),
            ryd_enabled: self.ryd_enabled,
            ryd_timeout: Duration::from_millis(self.ryd_timeout_ms),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server_config::ServerConfig;

    #[test]
    fn relay_section_defaults_match_runtime_defaults() {
        let config: ServerConfig = toml::from_str("").expect("empty file parses");
        let actual = config.relay.to_relay_config();
        let expected = RelayConfig::default();
        assert_eq!(actual.sponsorblock_servers, expected.sponsorblock_servers);
        assert_eq!(actual.cache_ttl, expected.cache_ttl);
        assert_eq!(actual.max_entries, expected.max_entries);
        assert_eq!(actual.max_dearrow_ids, expected.max_dearrow_ids);
        assert_eq!(actual.ryd_url, expected.ryd_url);
        assert_eq!(actual.ryd_enabled, expected.ryd_enabled);
        assert_eq!(actual.ryd_timeout, expected.ryd_timeout);
    }

    #[test]
    fn relay_section_overrides_parse() {
        let config: ServerConfig = toml::from_str(
            "[relay]\ncache_ttl_secs = 90\nmax_dearrow_ids = 10\nryd_url = \"http://127.0.0.1:9\"\nryd_enabled = false\nryd_timeout_ms = 250\n",
        )
        .expect("parses");
        assert_eq!(
            config.relay.to_relay_config().cache_ttl,
            Duration::from_secs(90),
            "overridden TTL converts to a Duration"
        );
        assert_eq!(
            config.relay.to_relay_config().max_dearrow_ids,
            10,
            "overridden chunk size parses"
        );
        assert_eq!(
            config.relay.to_relay_config().sponsorblock_servers,
            RelayConfig::default().sponsorblock_servers,
            "untouched fields keep their defaults"
        );
        assert_eq!(
            config.relay.to_relay_config().ryd_url,
            "http://127.0.0.1:9",
            "overridden RYD URL parses"
        );
        assert!(
            !config.relay.to_relay_config().ryd_enabled,
            "overridden RYD flag parses"
        );
        assert_eq!(
            config.relay.to_relay_config().ryd_timeout,
            Duration::from_millis(250),
            "overridden RYD timeout converts to a Duration"
        );
    }

    #[test]
    fn unknown_relay_key_is_an_error() {
        let result: Result<ServerConfig, _> = toml::from_str("[relay]\ncache_seconds = 1\n");
        assert!(
            result.is_err(),
            "deny_unknown_fields rejects unknown relay keys"
        );
    }
}
