//! Unit tests for the playlist-pref routes.

use super::*;

#[test]
fn playlist_id_rule_accepts_valid_and_rejects_invalid() {
    assert!(valid_playlist_id("a"), "one character is valid");
    let max = "a".repeat(128);
    assert!(valid_playlist_id(&max), "128 characters is valid");
    assert!(
        valid_playlist_id("PLabc_-9"),
        "letters, digits, dash and underscore are valid"
    );

    assert!(!valid_playlist_id(""), "empty is invalid");
    let too_long = "a".repeat(129);
    assert!(!valid_playlist_id(&too_long), "129 characters is invalid");
    assert!(!valid_playlist_id("a b"), "a space is invalid");
    assert!(!valid_playlist_id("a/b"), "a slash is invalid");
    assert!(!valid_playlist_id("a.b"), "a dot is invalid");
}

#[test]
fn pref_json_uses_camel_case_keys() {
    let item = PlaylistPrefItem {
        playlist_id: "abc".to_string(),
        remember_positions: false,
    };
    let value: serde_json::Value = serde_json::to_value(&item).expect("the item serializes");
    let object = value.as_object().expect("an object is serialized");
    assert_eq!(
        object.len(),
        2,
        "exactly playlistId and rememberPositions are serialized"
    );
    assert_eq!(object["playlistId"], "abc");
    assert_eq!(object["rememberPositions"], false);
}

#[test]
fn put_body_requires_bool_remember_positions() {
    let missing: Result<SetPlaylistPrefRequest, _> = serde_json::from_str("{}");
    assert!(missing.is_err(), "a missing rememberPositions is rejected");
    let wrong_type: Result<SetPlaylistPrefRequest, _> =
        serde_json::from_str(r#"{"rememberPositions": "true"}"#);
    assert!(wrong_type.is_err(), "a string value is rejected");
}
