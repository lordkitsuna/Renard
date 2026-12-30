//! Relay configuration.
//!
//! These are the code defaults; the server's `[relay]` config section
//! overrides them.

use std::time::Duration;

/// Settings shared by the SponsorBlock and DeArrow relay clients.
#[derive(Debug, Clone)]
pub struct RelayConfig {
    /// SponsorBlock/DeArrow servers, tried in order on failure.
    pub sponsorblock_servers: Vec<String>,
    /// TTL for both relay caches.
    pub cache_ttl: Duration,
    /// Maximum entries in each cache.
    pub max_entries: u64,
    /// Maximum video ids per DeArrow request; routes chunk to this (3.11b).
    pub max_dearrow_ids: usize,
    /// Base URL of the Return YouTube Dislike API.
    pub ryd_url: String,
    /// Whether the RYD rating lookup may run at all.
    pub ryd_enabled: bool,
    /// Maximum time to wait for the RYD rating before giving up.
    pub ryd_timeout: Duration,
}

impl Default for RelayConfig {
    fn default() -> Self {
        Self {
            sponsorblock_servers: vec![
                "https://sponsor.ajay.app".to_string(),
                "https://sponsorblock.kavin.rocks".to_string(),
            ],
            cache_ttl: Duration::from_secs(3600),
            max_entries: 10_000,
            max_dearrow_ids: 50,
            ryd_url: "https://returnyoutubedislikeapi.com".to_string(),
            ryd_enabled: true,
            ryd_timeout: Duration::from_millis(3000),
        }
    }
}
