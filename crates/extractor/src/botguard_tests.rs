use super::last_chars;
use super::{BotguardClient, BotguardConfig};
use model::streams::PoToken;
use time::OffsetDateTime;

#[test]
fn last_chars_never_cuts_inside_a_character() {
    // "é" is two bytes: a 3-byte budget would start inside the first one.
    assert_eq!(last_chars("éé", 3), "é");
    // U+FFFD (lossy stderr) is three bytes.
    assert_eq!(last_chars("a\u{fffd}b", 3), "b");
    assert_eq!(last_chars("short", 200), "short");
    assert_eq!(last_chars("abcdef", 2), "ef");
}

/// Storing a token drops the expired ones: the per-video cache must not
/// keep one entry for every video ever played.
#[test]
fn storing_a_token_drops_expired_ones() {
    let client = BotguardClient::new(BotguardConfig {
        bin: "unused-botguard".into(),
        snapshot_file: "unused-snapshot".into(),
    });
    let now = OffsetDateTime::now_utc();
    let hour = time::Duration::hours(1);
    client.store("expired", PoToken::new("a"), now - hour);
    client.store("fresh", PoToken::new("b"), now + hour);
    let cache = client.cache.lock().expect("cache lock");
    assert!(!cache.contains_key("expired"), "the expired token stays");
    assert!(cache.contains_key("fresh"), "the fresh token is gone");
}

/// A `valid_until` at the earliest date the binary can name is stale,
/// not a panic (the refresh margin used to be subtracted unchecked).
#[test]
fn an_earliest_valid_until_is_stale_not_a_panic() {
    let client = BotguardClient::new(BotguardConfig {
        bin: "unused-botguard".into(),
        snapshot_file: "unused-snapshot".into(),
    });
    let earliest = OffsetDateTime::new_utc(time::Date::MIN, time::Time::MIDNIGHT);
    client.store("ancient", PoToken::new("a"), earliest);
    assert!(
        client.cached("ancient").is_none(),
        "a token valid until the earliest date must not be served"
    );
}
