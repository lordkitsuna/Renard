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
