use std::time::Duration;

/// Per-method TTLs and size limits for [`CachedExtractor`].
#[derive(Debug, Clone)]
pub struct CacheConfig {
    /// How long `streams` results are kept.
    pub streams_ttl: Duration,
    /// How long `search` results are kept.
    pub search_ttl: Duration,
    /// How long `search_next` results are kept.
    pub search_next_ttl: Duration,
    /// How long `suggestions` results are kept.
    pub suggestions_ttl: Duration,
    /// How long `channel` results are kept.
    pub channel_ttl: Duration,
    /// How long `channel_by_name` results are kept.
    pub channel_by_name_ttl: Duration,
    /// How long `channel_next` results are kept.
    pub channel_next_ttl: Duration,
    /// How long `channel_tab` results are kept.
    pub channel_tab_ttl: Duration,
    /// How long `playlist` results are kept.
    pub playlist_ttl: Duration,
    /// How long `playlist_next` results are kept.
    pub playlist_next_ttl: Duration,
    /// How long `comments` results are kept.
    pub comments_ttl: Duration,
    /// How long `comments_next` results are kept.
    pub comments_next_ttl: Duration,
    /// How long `streams` results may be served as stale.
    pub streams_stale_ttl: Duration,
    /// How long `search` results may be served as stale.
    pub search_stale_ttl: Duration,
    /// How long `search_next` results may be served as stale.
    pub search_next_stale_ttl: Duration,
    /// How long `suggestions` results may be served as stale.
    pub suggestions_stale_ttl: Duration,
    /// How long `channel` results may be served as stale.
    pub channel_stale_ttl: Duration,
    /// How long `channel_by_name` results may be served as stale.
    pub channel_by_name_stale_ttl: Duration,
    /// How long `channel_next` results may be served as stale.
    pub channel_next_stale_ttl: Duration,
    /// How long `channel_tab` results may be served as stale.
    pub channel_tab_stale_ttl: Duration,
    /// How long `playlist` results may be served as stale.
    pub playlist_stale_ttl: Duration,
    /// How long `playlist_next` results may be served as stale.
    pub playlist_next_stale_ttl: Duration,
    /// How long `comments` results may be served as stale.
    pub comments_stale_ttl: Duration,
    /// How long `comments_next` results may be served as stale.
    pub comments_next_stale_ttl: Duration,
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

impl Default for CacheConfig {
    fn default() -> Self {
        Self {
            streams_ttl: Duration::from_secs(4 * 60 * 60),
            search_ttl: Duration::from_secs(10 * 60),
            search_next_ttl: Duration::from_secs(10 * 60),
            suggestions_ttl: Duration::from_secs(60 * 60),
            channel_ttl: Duration::from_secs(30 * 60),
            channel_by_name_ttl: Duration::from_secs(60 * 60),
            channel_next_ttl: Duration::from_secs(30 * 60),
            channel_tab_ttl: Duration::from_secs(30 * 60),
            playlist_ttl: Duration::from_secs(30 * 60),
            playlist_next_ttl: Duration::from_secs(30 * 60),
            comments_ttl: Duration::from_secs(10 * 60),
            comments_next_ttl: Duration::from_secs(10 * 60),
            // Stream links die after about 6 h, so a stale streams entry
            // would only produce dead links; everything else is stable.
            streams_stale_ttl: Duration::from_secs(5 * 60 * 60 + 30 * 60),
            search_stale_ttl: Duration::from_secs(24 * 60 * 60),
            search_next_stale_ttl: Duration::from_secs(24 * 60 * 60),
            suggestions_stale_ttl: Duration::from_secs(24 * 60 * 60),
            channel_stale_ttl: Duration::from_secs(24 * 60 * 60),
            channel_by_name_stale_ttl: Duration::from_secs(24 * 60 * 60),
            channel_next_stale_ttl: Duration::from_secs(24 * 60 * 60),
            channel_tab_stale_ttl: Duration::from_secs(24 * 60 * 60),
            playlist_stale_ttl: Duration::from_secs(24 * 60 * 60),
            playlist_next_stale_ttl: Duration::from_secs(24 * 60 * 60),
            comments_stale_ttl: Duration::from_secs(24 * 60 * 60),
            comments_next_stale_ttl: Duration::from_secs(24 * 60 * 60),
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
