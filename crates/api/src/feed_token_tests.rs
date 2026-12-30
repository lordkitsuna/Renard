//! Unit tests for the feed token's form and its feed URL.

use super::*;

#[test]
fn feed_tokens_are_told_apart_by_their_form() {
    let hex = "0123456789abcdef".repeat(4);
    assert!(
        is_feed_token(&format!("rft_{hex}")),
        "prefix and 64 hex digits"
    );
    for not_one in [
        hex.clone(),
        format!("rpk_{hex}"),
        format!("rft_{}", &hex[1..]),
        format!("rft_{hex}0"),
        format!("rft_{}", hex.to_uppercase()),
        "rft_".to_owned(),
        String::new(),
    ] {
        assert!(!is_feed_token(&not_one), "{not_one:?} is not a feed token");
    }
}

#[test]
fn the_feed_url_carries_the_token() {
    assert_eq!(
        feed_rss_url("https://example.org/", "rft_abc"),
        "https://example.org/feed/rss?authToken=rft_abc",
        "one slash between the base and the path"
    );
    assert_eq!(
        feed_rss_url("https://example.org", "rft_abc"),
        "https://example.org/feed/rss?authToken=rft_abc",
        "a base without a trailing slash"
    );
}
