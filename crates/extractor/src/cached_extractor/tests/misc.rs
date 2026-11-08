use super::*;

#[test]
fn default_stale_ttls_match_design() {
    let config = CacheConfig::default();
    assert!(
        config.streams_stale_ttl < Duration::from_secs(6 * 60 * 60),
        "streams stale ttl {:?} must stay under 6 h",
        config.streams_stale_ttl
    );
    let day = Duration::from_secs(24 * 60 * 60);
    assert_eq!(config.search_stale_ttl, day);
    assert_eq!(config.search_next_stale_ttl, day);
    assert_eq!(config.suggestions_stale_ttl, day);
    assert_eq!(config.channel_stale_ttl, day);
    assert_eq!(config.channel_by_name_stale_ttl, day);
    assert_eq!(config.channel_next_stale_ttl, day);
    assert_eq!(config.channel_tab_stale_ttl, day);
}
