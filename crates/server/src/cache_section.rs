//! The `[cache]` section of the server config.

use std::time::Duration;

use extractor::CacheConfig;

/// Cache settings of the extractor; durations in integer seconds, entry
/// counts per method.
#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CacheSection {
    /// How long `streams` results are kept.
    pub streams_ttl_secs: u64,
    /// How long `search` results are kept.
    pub search_ttl_secs: u64,
    /// How long `search_next` results are kept.
    pub search_next_ttl_secs: u64,
    /// How long `suggestions` results are kept.
    pub suggestions_ttl_secs: u64,
    /// How long `channel` results are kept.
    pub channel_ttl_secs: u64,
    /// How long `channel_by_name` results are kept.
    pub channel_by_name_ttl_secs: u64,
    /// How long `channel_next` results are kept.
    pub channel_next_ttl_secs: u64,
    /// How long `channel_tab` results are kept.
    pub channel_tab_ttl_secs: u64,
    /// How long `playlist` results are kept.
    pub playlist_ttl_secs: u64,
    /// How long `playlist_next` results are kept.
    pub playlist_next_ttl_secs: u64,
    /// How long `comments` results are kept.
    pub comments_ttl_secs: u64,
    /// How long `comments_next` results are kept.
    pub comments_next_ttl_secs: u64,
    /// How long `streams` results may be served as stale.
    pub streams_stale_ttl_secs: u64,
    /// How long `search` results may be served as stale.
    pub search_stale_ttl_secs: u64,
    /// How long `search_next` results may be served as stale.
    pub search_next_stale_ttl_secs: u64,
    /// How long `suggestions` results may be served as stale.
    pub suggestions_stale_ttl_secs: u64,
    /// How long `channel` results may be served as stale.
    pub channel_stale_ttl_secs: u64,
    /// How long `channel_by_name` results may be served as stale.
    pub channel_by_name_stale_ttl_secs: u64,
    /// How long `channel_next` results may be served as stale.
    pub channel_next_stale_ttl_secs: u64,
    /// How long `channel_tab` results may be served as stale.
    pub channel_tab_stale_ttl_secs: u64,
    /// How long `playlist` results may be served as stale.
    pub playlist_stale_ttl_secs: u64,
    /// How long `playlist_next` results may be served as stale.
    pub playlist_next_stale_ttl_secs: u64,
    /// How long `comments` results may be served as stale.
    pub comments_stale_ttl_secs: u64,
    /// How long `comments_next` results may be served as stale.
    pub comments_next_stale_ttl_secs: u64,
    /// Maximum number of `streams` entries.
    pub streams_max: u64,
    /// Maximum number of `search` entries.
    pub search_max: u64,
    /// Maximum number of `search_next` entries.
    pub search_next_max: u64,
    /// Maximum number of `suggestions` entries.
    pub suggestions_max: u64,
    /// Maximum number of `channel` entries.
    pub channel_max: u64,
    /// Maximum number of `channel_by_name` entries.
    pub channel_by_name_max: u64,
    /// Maximum number of `channel_next` entries.
    pub channel_next_max: u64,
    /// Maximum number of `channel_tab` entries.
    pub channel_tab_max: u64,
    /// Maximum number of `playlist` entries.
    pub playlist_max: u64,
    /// Maximum number of `playlist_next` entries.
    pub playlist_next_max: u64,
    /// Maximum number of `comments` entries.
    pub comments_max: u64,
    /// Maximum number of `comments_next` entries.
    pub comments_next_max: u64,
}

impl Default for CacheSection {
    fn default() -> Self {
        Self {
            streams_ttl_secs: 4 * 60 * 60,
            search_ttl_secs: 10 * 60,
            search_next_ttl_secs: 10 * 60,
            suggestions_ttl_secs: 60 * 60,
            channel_ttl_secs: 30 * 60,
            channel_by_name_ttl_secs: 60 * 60,
            channel_next_ttl_secs: 30 * 60,
            channel_tab_ttl_secs: 30 * 60,
            playlist_ttl_secs: 30 * 60,
            playlist_next_ttl_secs: 30 * 60,
            comments_ttl_secs: 10 * 60,
            comments_next_ttl_secs: 10 * 60,
            // Stream links die after about 6 h, so a stale streams entry
            // would only produce dead links; everything else is stable.
            streams_stale_ttl_secs: 5 * 60 * 60 + 30 * 60,
            search_stale_ttl_secs: 24 * 60 * 60,
            search_next_stale_ttl_secs: 24 * 60 * 60,
            suggestions_stale_ttl_secs: 24 * 60 * 60,
            channel_stale_ttl_secs: 24 * 60 * 60,
            channel_by_name_stale_ttl_secs: 24 * 60 * 60,
            channel_next_stale_ttl_secs: 24 * 60 * 60,
            channel_tab_stale_ttl_secs: 24 * 60 * 60,
            playlist_stale_ttl_secs: 24 * 60 * 60,
            playlist_next_stale_ttl_secs: 24 * 60 * 60,
            comments_stale_ttl_secs: 24 * 60 * 60,
            comments_next_stale_ttl_secs: 24 * 60 * 60,
            streams_max: 10_000,
            search_max: 10_000,
            search_next_max: 10_000,
            suggestions_max: 10_000,
            channel_max: 10_000,
            channel_by_name_max: 10_000,
            channel_next_max: 10_000,
            channel_tab_max: 10_000,
            playlist_max: 10_000,
            playlist_next_max: 10_000,
            comments_max: 10_000,
            comments_next_max: 10_000,
        }
    }
}

impl CacheSection {
    /// The runtime cache config these settings describe.
    pub fn to_cache_config(&self) -> CacheConfig {
        CacheConfig {
            streams_ttl: Duration::from_secs(self.streams_ttl_secs),
            search_ttl: Duration::from_secs(self.search_ttl_secs),
            search_next_ttl: Duration::from_secs(self.search_next_ttl_secs),
            suggestions_ttl: Duration::from_secs(self.suggestions_ttl_secs),
            channel_ttl: Duration::from_secs(self.channel_ttl_secs),
            channel_by_name_ttl: Duration::from_secs(self.channel_by_name_ttl_secs),
            channel_next_ttl: Duration::from_secs(self.channel_next_ttl_secs),
            channel_tab_ttl: Duration::from_secs(self.channel_tab_ttl_secs),
            playlist_ttl: Duration::from_secs(self.playlist_ttl_secs),
            playlist_next_ttl: Duration::from_secs(self.playlist_next_ttl_secs),
            comments_ttl: Duration::from_secs(self.comments_ttl_secs),
            comments_next_ttl: Duration::from_secs(self.comments_next_ttl_secs),
            streams_stale_ttl: Duration::from_secs(self.streams_stale_ttl_secs),
            search_stale_ttl: Duration::from_secs(self.search_stale_ttl_secs),
            search_next_stale_ttl: Duration::from_secs(self.search_next_stale_ttl_secs),
            suggestions_stale_ttl: Duration::from_secs(self.suggestions_stale_ttl_secs),
            channel_stale_ttl: Duration::from_secs(self.channel_stale_ttl_secs),
            channel_by_name_stale_ttl: Duration::from_secs(self.channel_by_name_stale_ttl_secs),
            channel_next_stale_ttl: Duration::from_secs(self.channel_next_stale_ttl_secs),
            channel_tab_stale_ttl: Duration::from_secs(self.channel_tab_stale_ttl_secs),
            playlist_stale_ttl: Duration::from_secs(self.playlist_stale_ttl_secs),
            playlist_next_stale_ttl: Duration::from_secs(self.playlist_next_stale_ttl_secs),
            comments_stale_ttl: Duration::from_secs(self.comments_stale_ttl_secs),
            comments_next_stale_ttl: Duration::from_secs(self.comments_next_stale_ttl_secs),
            streams_max: self.streams_max,
            search_max: self.search_max,
            search_next_max: self.search_next_max,
            suggestions_max: self.suggestions_max,
            channel_max: self.channel_max,
            channel_by_name_max: self.channel_by_name_max,
            channel_next_max: self.channel_next_max,
            channel_tab_max: self.channel_tab_max,
            playlist_max: self.playlist_max,
            playlist_next_max: self.playlist_next_max,
            comments_max: self.comments_max,
            comments_next_max: self.comments_next_max,
        }
    }
}

#[cfg(test)]
#[path = "cache_section_tests.rs"]
mod tests;
