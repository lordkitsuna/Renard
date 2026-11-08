//! Unit tests for the subscription validation and body parsing (no network).

use axum::body::Bytes;

use super::*;

#[test]
fn valid_channel_ids_are_accepted() {
    assert!(
        is_valid_channel_id("UC01234567890123456789AB"),
        "a 24-character UC id is valid"
    );
    assert!(
        is_valid_channel_id("UC_-01234567890123456789"),
        "underscores and dashes are allowed"
    );
    assert!(
        is_valid_channel_id("UCaBcD123456789012345678"),
        "lowercase letters are allowed"
    );
}

#[test]
fn invalid_channel_ids_are_rejected() {
    assert!(
        !is_valid_channel_id("AB01234567890123456789AB"),
        "the UC prefix is required"
    );
    assert!(
        !is_valid_channel_id("Uc01234567890123456789AB"),
        "a lowercase prefix is rejected"
    );
    assert!(
        !is_valid_channel_id("UC01234567890123456789A"),
        "23 characters are too short"
    );
    assert!(
        !is_valid_channel_id("UC01234567890123456789ABC"),
        "25 characters are too long"
    );
    assert!(
        !is_valid_channel_id("UC0123456789012345678.89"),
        "non-alphanumeric characters are rejected"
    );
    assert!(!is_valid_channel_id(""), "an empty id is rejected");
}

#[test]
fn a_missing_or_blank_channel_id_is_invalid() {
    let body = Bytes::from_static(b"{}");
    assert!(
        channel_id_from_body(&body).is_err(),
        "a missing channelId is a 400"
    );

    let body = Bytes::from_static(b"{\"channelId\": \"\"}");
    assert!(
        channel_id_from_body(&body).is_err(),
        "an empty channelId is a 400"
    );

    let body = Bytes::from_static(b"{\"channelId\": \"   \"}");
    assert!(
        channel_id_from_body(&body).is_err(),
        "a blank channelId is a 400"
    );

    let body = Bytes::from_static(b"not json");
    assert!(
        channel_id_from_body(&body).is_err(),
        "an unparsable body is a 400"
    );
}

#[test]
fn the_channel_id_body_is_trimmed() {
    let id = " UC01234567890123456789AB ";
    let body = Bytes::from(serde_json::to_vec(&serde_json::json!({ "channelId": id })).unwrap());
    let parsed = channel_id_from_body(&body).expect("a trimmed id is valid");
    assert_eq!(parsed, "UC01234567890123456789AB");
}

#[test]
fn invalid_ids_are_skipped_in_an_ids_body() {
    let body = Bytes::from_static(
        br#"["UC01234567890123456789AB", "UC01234567890123456789", 42, null, "UC98765432101234567890CD"]"#,
    );
    let ids = channel_ids_from_body(&body, 10).expect("the body is an array");
    assert_eq!(
        ids,
        ["UC01234567890123456789AB", "UC98765432101234567890CD"],
        "the valid ids are kept in order and the rest is skipped"
    );
}

#[test]
fn too_many_ids_are_rejected() {
    let ids = [
        "UC01234567890123456789AB",
        "UC98765432101234567890CD",
        "UC11111111111111111111",
    ];
    let body = Bytes::from(serde_json::to_vec(&serde_json::json!(ids)).unwrap());
    assert!(
        channel_ids_from_body(&body, 2).is_err(),
        "an array beyond the cap is a 400 even though the ids are valid"
    );
    assert!(
        channel_ids_from_body(&body, 3).is_ok(),
        "exactly the cap is allowed"
    );
}

#[test]
fn a_non_array_body_is_rejected() {
    let body = Bytes::from_static(b"{}");
    assert!(
        channel_ids_from_body(&body, 10).is_err(),
        "an object body is a 400"
    );
}
