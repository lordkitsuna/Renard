use super::*;
use crate::server_config::ServerConfig;

/// `CacheConfig` has no `PartialEq`, so compare every field by hand.
fn assert_cache_eq(actual: &CacheConfig, expected: &CacheConfig) {
    assert_eq!(actual.streams_ttl, expected.streams_ttl, "streams_ttl");
    assert_eq!(actual.search_ttl, expected.search_ttl, "search_ttl");
    assert_eq!(
        actual.search_next_ttl, expected.search_next_ttl,
        "search_next_ttl"
    );
    assert_eq!(
        actual.suggestions_ttl, expected.suggestions_ttl,
        "suggestions_ttl"
    );
    assert_eq!(actual.channel_ttl, expected.channel_ttl, "channel_ttl");
    assert_eq!(
        actual.channel_by_name_ttl, expected.channel_by_name_ttl,
        "channel_by_name_ttl"
    );
    assert_eq!(
        actual.channel_next_ttl, expected.channel_next_ttl,
        "channel_next_ttl"
    );
    assert_eq!(
        actual.channel_tab_ttl, expected.channel_tab_ttl,
        "channel_tab_ttl"
    );
    assert_eq!(actual.playlist_ttl, expected.playlist_ttl, "playlist_ttl");
    assert_eq!(
        actual.playlist_next_ttl, expected.playlist_next_ttl,
        "playlist_next_ttl"
    );
    assert_eq!(actual.comments_ttl, expected.comments_ttl, "comments_ttl");
    assert_eq!(
        actual.comments_next_ttl, expected.comments_next_ttl,
        "comments_next_ttl"
    );
    assert_eq!(
        actual.streams_stale_ttl, expected.streams_stale_ttl,
        "streams_stale_ttl"
    );
    assert_eq!(
        actual.search_stale_ttl, expected.search_stale_ttl,
        "search_stale_ttl"
    );
    assert_eq!(
        actual.search_next_stale_ttl, expected.search_next_stale_ttl,
        "search_next_stale_ttl"
    );
    assert_eq!(
        actual.suggestions_stale_ttl, expected.suggestions_stale_ttl,
        "suggestions_stale_ttl"
    );
    assert_eq!(
        actual.channel_stale_ttl, expected.channel_stale_ttl,
        "channel_stale_ttl"
    );
    assert_eq!(
        actual.channel_by_name_stale_ttl, expected.channel_by_name_stale_ttl,
        "channel_by_name_stale_ttl"
    );
    assert_eq!(
        actual.channel_next_stale_ttl, expected.channel_next_stale_ttl,
        "channel_next_stale_ttl"
    );
    assert_eq!(
        actual.channel_tab_stale_ttl, expected.channel_tab_stale_ttl,
        "channel_tab_stale_ttl"
    );
    assert_eq!(
        actual.playlist_stale_ttl, expected.playlist_stale_ttl,
        "playlist_stale_ttl"
    );
    assert_eq!(
        actual.playlist_next_stale_ttl, expected.playlist_next_stale_ttl,
        "playlist_next_stale_ttl"
    );
    assert_eq!(
        actual.comments_stale_ttl, expected.comments_stale_ttl,
        "comments_stale_ttl"
    );
    assert_eq!(
        actual.comments_next_stale_ttl, expected.comments_next_stale_ttl,
        "comments_next_stale_ttl"
    );
    assert_eq!(actual.streams_max, expected.streams_max, "streams_max");
    assert_eq!(actual.search_max, expected.search_max, "search_max");
    assert_eq!(
        actual.search_next_max, expected.search_next_max,
        "search_next_max"
    );
    assert_eq!(
        actual.suggestions_max, expected.suggestions_max,
        "suggestions_max"
    );
    assert_eq!(actual.channel_max, expected.channel_max, "channel_max");
    assert_eq!(
        actual.channel_by_name_max, expected.channel_by_name_max,
        "channel_by_name_max"
    );
    assert_eq!(
        actual.channel_next_max, expected.channel_next_max,
        "channel_next_max"
    );
    assert_eq!(
        actual.channel_tab_max, expected.channel_tab_max,
        "channel_tab_max"
    );
    assert_eq!(actual.playlist_max, expected.playlist_max, "playlist_max");
    assert_eq!(
        actual.playlist_next_max, expected.playlist_next_max,
        "playlist_next_max"
    );
    assert_eq!(actual.comments_max, expected.comments_max, "comments_max");
    assert_eq!(
        actual.comments_next_max, expected.comments_next_max,
        "comments_next_max"
    );
}

#[test]
fn cache_section_defaults_match_runtime_defaults() {
    let config: ServerConfig = toml::from_str("").expect("empty file parses");
    assert_cache_eq(&config.cache.to_cache_config(), &CacheConfig::default());
}

#[test]
fn cache_section_overrides_parse() {
    let config: ServerConfig =
        toml::from_str("[cache]\nstreams_ttl_secs = 120\nstreams_max = 7\n").expect("parses");
    assert_eq!(
        config.cache.to_cache_config().streams_ttl,
        Duration::from_secs(120),
        "overridden TTL converts to a Duration"
    );
    assert_eq!(
        config.cache.to_cache_config().streams_max,
        7,
        "overridden max parses"
    );
    assert_eq!(
        config.cache.to_cache_config().search_ttl,
        CacheConfig::default().search_ttl,
        "untouched fields keep their defaults"
    );
}

#[test]
fn unknown_cache_key_is_an_error() {
    let result: Result<ServerConfig, _> = toml::from_str("[cache]\nstreams_ttls = 1\n");
    assert!(
        result.is_err(),
        "deny_unknown_fields rejects unknown cache keys"
    );
}
