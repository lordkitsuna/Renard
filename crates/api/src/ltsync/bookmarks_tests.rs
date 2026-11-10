//! The pure unit tests of the v1 playlist-bookmark routes: the mappings,
//! the input validation limits and the playlist id validator.

use super::*;

fn test_channel() -> LtChannel {
    LtChannel {
        id: "UCtest".to_string(),
        name: "The Uploader".to_string(),
        avatar: Some("https://example.com/avatar.png".to_string()),
        verified: true,
    }
}

fn test_bookmark() -> LtBookmark {
    LtBookmark {
        playlist: LtBookmarkPlaylist {
            id: "PLabc_-123".to_string(),
            title: "  A saved playlist  ".to_string(),
            description: " A long list  ".to_string(),
            thumbnail_url: Some("https://example.com/thumb.png".to_string()),
            video_count: Some(42),
        },
        uploader: test_channel(),
    }
}

fn stored_bookmark(bookmark: &LtBookmark) -> db::Bookmark {
    bookmark_to_db(bookmark)
}

#[test]
fn bookmark_maps_round_trip() {
    let bookmark = test_bookmark();
    let stored = bookmark_to_db(&bookmark);
    assert_eq!(stored.playlist_id, "PLabc_-123");
    assert_eq!(stored.title, "A saved playlist");
    assert_eq!(stored.description, "A long list");
    assert_eq!(stored.uploader_channel_id.as_deref(), Some("UCtest"));
    let mapped = bookmark_to_lt(&stored);
    assert_eq!(mapped.playlist.id, stored.playlist_id);
    assert_eq!(mapped.uploader, test_channel());
}

#[test]
fn bookmark_null_thumbnail_and_video_count_stay_null() {
    let bookmark = LtBookmark {
        playlist: LtBookmarkPlaylist {
            id: "PLabc_-123".to_string(),
            title: "No extras".to_string(),
            description: String::new(),
            thumbnail_url: None,
            video_count: None,
        },
        uploader: test_channel(),
    };
    let stored = stored_bookmark(&bookmark);
    assert!(stored.thumbnail_url.is_none());
    assert!(stored.video_count.is_none());
    let mapped = bookmark_to_lt(&stored);
    assert!(mapped.playlist.thumbnail_url.is_none());
    assert!(mapped.playlist.video_count.is_none());
}

#[test]
fn bookmark_missing_description_defaults_to_empty() {
    let json = r#"{
        "playlist": {"id": "PLabc_-123", "title": "A saved playlist"},
        "uploader": {"id": "UCtest", "name": "The Uploader", "verified": false}
    }"#;
    let bookmark: LtBookmark = serde_json::from_str(json).unwrap();
    assert_eq!(bookmark.playlist.description, "");
    assert!(valid_bookmark(&bookmark).is_ok());
}

#[test]
fn bookmark_title_is_trimmed() {
    let bookmark = test_bookmark();
    let stored = stored_bookmark(&bookmark);
    assert_eq!(stored.title, "A saved playlist");
    assert_eq!(stored.description, "A long list");
}

#[test]
fn limits_reject_overlong_url_and_name() {
    let mut bookmark = test_bookmark();
    bookmark.playlist.thumbnail_url = Some("x".repeat(MAX_URL_LENGTH));
    assert!(valid_bookmark(&bookmark).is_ok());
    bookmark.playlist.thumbnail_url = Some("x".repeat(MAX_URL_LENGTH + 1));
    assert!(valid_bookmark(&bookmark).is_err());
    bookmark.playlist.thumbnail_url = None;
    bookmark.uploader.name = "n".repeat(MAX_UPLOADER_NAME_LENGTH);
    assert!(valid_bookmark(&bookmark).is_ok());
    bookmark.uploader.name = "n".repeat(MAX_UPLOADER_NAME_LENGTH + 1);
    assert!(valid_bookmark(&bookmark).is_err());
}

#[test]
fn valid_public_playlist_id_accepts_real_ids() {
    assert!(valid_public_playlist_id("PLabc_-123"));
    assert!(valid_public_playlist_id("OLAK5uy_x"));
    assert!(valid_public_playlist_id(&format!(
        "P{}",
        "a".repeat(MAX_PLAYLIST_ID_LENGTH - 1)
    )));
}

#[test]
fn valid_public_playlist_id_rejects_bad_ids() {
    assert!(!valid_public_playlist_id(""));
    assert!(!valid_public_playlist_id(
        &"a".repeat(MAX_PLAYLIST_ID_LENGTH + 1)
    ));
    assert!(!valid_public_playlist_id("PLabc -123"));
    assert!(!valid_public_playlist_id("PLabc/123"));
    assert!(!valid_public_playlist_id("PLabc.123"));
    assert!(!valid_public_playlist_id("Pïde"));
}
