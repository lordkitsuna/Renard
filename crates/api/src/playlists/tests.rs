use uuid::Uuid;

use crate::playlists::base::{
    CreatePlaylistResponse, PlaylistItem, playlist_description, playlist_name,
};
use crate::playlists::import::{import_playlist_parts, video_id_from_entry};

#[test]
fn playlist_name_trims_and_rejects_invalid() {
    assert_eq!(
        playlist_name(&Some("  my playlist  ".to_owned())).as_deref(),
        Some("my playlist")
    );
    assert_eq!(playlist_name(&Some("   ".to_owned())), None);
    assert_eq!(playlist_name(&None), None);
    assert_eq!(playlist_name(&Some("a".repeat(101))), None);
    assert_eq!(
        playlist_name(&Some("a".repeat(100))).map(|s| s.len()),
        Some(100)
    );
}

#[test]
fn playlist_description_rejects_too_long() {
    assert_eq!(
        playlist_description(&Some("a".repeat(1000))).map(|s| s.len()),
        Some(1000)
    );
    assert_eq!(playlist_description(&Some("a".repeat(1001))), None);
    assert_eq!(playlist_description(&None), None);
}

#[test]
fn create_playlist_response_uses_piped_field_names() {
    let response = CreatePlaylistResponse {
        playlist_id: Uuid::parse_str("00000000-0000-0000-0000-000000000000").unwrap(),
    };
    let value = serde_json::to_value(response).unwrap();
    assert!(value.get("playlistId").is_some());
}

#[test]
fn playlist_item_uses_piped_field_names() {
    let item = PlaylistItem {
        id: Uuid::parse_str("00000000-0000-0000-0000-000000000000").unwrap(),
        name: "n".to_owned(),
        short_description: "d".to_owned(),
        thumbnail: None,
        videos: 0,
    };
    let value = serde_json::to_value(item).unwrap();
    assert!(value.get("shortDescription").is_some());
    assert!(value.get("videos").is_some());
    assert!(value.get("thumbnail").is_none());
}

#[test]
fn import_playlist_parses_object_form() {
    let body = serde_json::json!({
        "playlistName": "  mine  ",
        "videoIds": ["aBcDeFgHiJk", "x"]
    });
    let (name, ids) = import_playlist_parts(&body).unwrap();
    assert_eq!(name, "mine");
    assert_eq!(ids, vec!["aBcDeFgHiJk".to_owned(), "x".to_owned()]);
}

#[test]
fn import_playlist_parses_array_form() {
    let body = serde_json::json!([
        {"name": "imported", "videos": ["aBcDeFgHiJk"]},
        {"name": "ignored", "videos": ["kIjGhFeDcBa"]}
    ]);
    let (name, ids) = import_playlist_parts(&body).unwrap();
    assert_eq!(name, "imported");
    assert_eq!(ids, vec!["aBcDeFgHiJk".to_owned()]);
}

#[test]
fn import_playlist_rejects_missing_name_or_videos() {
    assert!(import_playlist_parts(&serde_json::json!({"videoIds": []})).is_err());
    assert!(import_playlist_parts(&serde_json::json!({"playlistName": "n"})).is_err());
    assert!(import_playlist_parts(&serde_json::json!([])).is_err());
    assert!(import_playlist_parts(&serde_json::json!("nope")).is_err());
}

#[test]
fn video_id_from_entry_extracts_bare_and_urls() {
    assert!(video_id_from_entry("aBcDeFgHiJk").is_some());
    assert!(video_id_from_entry("https://youtu.be/aBcDeFgHiJk?si=zzz").is_some());
    assert!(video_id_from_entry("https://www.youtube.com/watch?v=aBcDeFgHiJk&t=30s").is_some());
    assert!(video_id_from_entry("not a video").is_none());
    assert!(video_id_from_entry("https://youtu.be/").is_none());
}

#[test]
fn the_playlist_limit_is_a_bad_request_naming_the_limit() {
    use crate::playlists::base::{PLAYLIST_LIMIT, create_failure};

    assert!(
        PLAYLIST_LIMIT.contains(&db::MAX_USER_PLAYLISTS.to_string()),
        "the message names the limit: {PLAYLIST_LIMIT}"
    );
    let limit = create_failure(&db::DbError::LimitReached("playlists per user"));
    assert_eq!(limit.status(), axum::http::StatusCode::BAD_REQUEST);
    assert_eq!(limit.message(), PLAYLIST_LIMIT);
    let other = create_failure(&db::DbError::InvalidInput("x"));
    assert_eq!(
        other.status(),
        axum::http::StatusCode::INTERNAL_SERVER_ERROR,
        "other failures stay storage failures"
    );
    assert_eq!(
        crate::PlaylistOpError::TooMany.message(),
        PLAYLIST_LIMIT,
        "the web UI shows the same text"
    );
}
