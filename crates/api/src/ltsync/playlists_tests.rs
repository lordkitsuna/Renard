//! Unit tests for the v1 playlist mappings and the reused validation.

use super::{
    LtChannel, LtCreateVideo, MAX_ID_LEN, MAX_NAME_LEN, MAX_TITLE_LEN, MAX_URL_LEN,
    check_video_limits, create_video_to_v1, v1_video_to_create_video,
};
use crate::playlists::{playlist_name, valid_video_ids};

/// A v1 video with every field set, for the mapping tests.
fn full_create_video() -> LtCreateVideo {
    LtCreateVideo {
        id: "abcdefghijk".to_owned(),
        title: "A title".to_owned(),
        thumbnail_url: "https://example.com/thumbnail.jpg".to_owned(),
        duration: 123,
        upload_date: 456,
        uploader: LtChannel {
            id: "UCabcdefghijklmnopqrstuv".to_owned(),
            name: "A channel".to_owned(),
            avatar: Some("https://example.com/avatar.jpg".to_owned()),
            verified: true,
        },
    }
}

#[test]
fn create_video_maps_negative_duration_to_none() {
    let video = LtCreateVideo {
        duration: -1,
        ..full_create_video()
    };
    let stored = create_video_to_v1(&video);
    assert_eq!(stored.duration, None, "a negative duration is not stored");
    let video = LtCreateVideo {
        duration: 0,
        ..full_create_video()
    };
    let stored = create_video_to_v1(&video);
    assert_eq!(stored.duration, Some(0), "a zero duration is stored");
}

#[test]
fn v1_video_maps_missing_fields_to_defaults() {
    let stored = db::V1Video {
        video_id: "abcdefghijk".to_owned(),
        title: None,
        thumbnail_url: None,
        duration: None,
        upload_date: None,
        uploader_channel_id: None,
        uploader_name: None,
        uploader_avatar: None,
        uploader_verified: false,
    };
    let video = v1_video_to_create_video(&stored);
    assert_eq!(video.title, "", "a missing title becomes the empty string");
    assert_eq!(
        video.thumbnail_url, "",
        "a missing thumbnail becomes the empty string"
    );
    assert_eq!(video.duration, -1, "a missing duration becomes -1");
    assert_eq!(video.upload_date, 0, "a missing upload date becomes 0");
    assert_eq!(video.uploader.id, "", "a missing channel id becomes empty");
    assert_eq!(
        video.uploader.name, "",
        "a missing channel name becomes empty"
    );
    assert_eq!(video.uploader.avatar, None, "a missing avatar stays null");
    assert!(!video.uploader.verified, "a missing flag stays false");
}

#[test]
fn create_video_round_trips_through_v1_video() {
    let video = full_create_video();
    let stored = create_video_to_v1(&video);
    assert_eq!(
        v1_video_to_create_video(&stored),
        video,
        "the mapping round-trips"
    );
}

#[test]
fn blank_title_is_rejected_by_the_shared_validator() {
    assert_eq!(playlist_name(&None), None, "a missing title is rejected");
    assert_eq!(
        playlist_name(&Some("   ".to_owned())),
        None,
        "a blank title is rejected"
    );
    assert_eq!(
        playlist_name(&Some("  A title  ".to_owned())).as_deref(),
        Some("A title"),
        "a title is trimmed"
    );
}

#[test]
fn lt_channel_json_has_exactly_id_name_avatar_verified() {
    let channel = LtChannel {
        id: "UCabcdefghijklmnopqrstuv".to_owned(),
        name: "A channel".to_owned(),
        avatar: None,
        verified: true,
    };
    let value = serde_json::to_value(&channel).expect("the channel serializes");
    let mut keys: Vec<&str> = value
        .as_object()
        .expect("an object is returned")
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        ["avatar", "id", "name", "verified"],
        "the keys are exactly the contract's four"
    );
    assert!(value["avatar"].is_null(), "a missing avatar is null");
    assert_eq!(value["verified"], true);
}

#[test]
fn video_limits_accept_values_exactly_at_the_limit() {
    let video = LtCreateVideo {
        id: "abcdefghijk".to_owned(),
        title: "t".repeat(MAX_TITLE_LEN),
        thumbnail_url: "x".repeat(MAX_URL_LEN),
        duration: -1,
        upload_date: 0,
        uploader: LtChannel {
            id: "c".repeat(MAX_ID_LEN),
            name: "n".repeat(MAX_NAME_LEN),
            avatar: Some("x".repeat(MAX_URL_LEN)),
            verified: false,
        },
    };
    assert!(
        check_video_limits(&video).is_ok(),
        "values exactly at the limit are accepted"
    );
}

/// The limits check with one field of `video` pushed one past its limit.
fn one_over(apply: fn(&mut LtCreateVideo)) -> bool {
    let mut video = full_create_video();
    apply(&mut video);
    check_video_limits(&video).is_err()
}

#[test]
fn video_limits_reject_one_over() {
    assert!(
        one_over(|video| video.title = "t".repeat(MAX_TITLE_LEN + 1)),
        "a title one over the limit is rejected"
    );
    assert!(
        one_over(|video| video.thumbnail_url = "x".repeat(MAX_URL_LEN + 1)),
        "a thumbnail one over the limit is rejected"
    );
    assert!(
        one_over(|video| video.uploader.avatar = Some("x".repeat(MAX_URL_LEN + 1))),
        "an avatar one over the limit is rejected"
    );
    assert!(
        one_over(|video| video.uploader.name = "n".repeat(MAX_NAME_LEN + 1)),
        "an uploader name one over the limit is rejected"
    );
    assert!(
        one_over(|video| video.uploader.id = "c".repeat(MAX_ID_LEN + 1)),
        "an uploader id one over the limit is rejected"
    );
}

#[test]
fn invalid_video_ids_are_rejected_by_the_shared_validator() {
    assert!(
        valid_video_ids(&["abcdefghijk".to_owned()]).is_ok(),
        "an 11-character id is accepted"
    );
    assert!(
        valid_video_ids(&["abcdefghij".to_owned()]).is_err(),
        "a 10-character id is rejected"
    );
    assert!(
        valid_video_ids(&["abcdefghijk/".to_owned()]).is_err(),
        "an id with a special character is rejected"
    );
}
