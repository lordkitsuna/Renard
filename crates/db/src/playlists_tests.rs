//! Tests for the playlist repository (require a test database).

use crate::TestDb;

/// The add, list, remove and clear paths round-trip without SQL errors.
#[tokio::test]
#[ignore = "requires test database"]
async fn playlist_videos_round_trip() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let user = db
        .create_user("alice", "hash", true)
        .await
        .expect("create user succeeds");
    let playlist_id = db
        .create_playlist(user.id, "Mix")
        .await
        .expect("create playlist succeeds");

    let videos = [
        crate::PlaylistVideoInput {
            video_id: "aBcDeFgHiJk".to_string(),
            title: None,
            uploader_name: None,
            uploader_url: None,
            thumbnail_url: None,
            duration: None,
        },
        crate::PlaylistVideoInput {
            video_id: "kLmNoPqRsTu".to_string(),
            title: Some("A title".to_string()),
            uploader_name: Some("An uploader".to_string()),
            uploader_url: Some("/channel/x".to_string()),
            thumbnail_url: Some("https://example.com/t.png".to_string()),
            duration: Some(123),
        },
    ];
    let added = db
        .add_playlist_videos(playlist_id, &videos)
        .await
        .expect("add succeeds");
    assert_eq!(added, 2, "both videos are inserted");

    let rows = db
        .list_playlist_videos(playlist_id)
        .await
        .expect("list succeeds");
    assert_eq!(rows.len(), 2, "both rows come back");
    assert_eq!(rows[0].position, 0, "the first video is at position 0");
    assert_eq!(rows[1].position, 1, "the second video is at position 1");
    assert_eq!(rows[1].title.as_deref(), Some("A title"));
    assert_eq!(rows[1].duration, Some(123));

    let removed = db
        .remove_playlist_video_at(playlist_id, 0)
        .await
        .expect("remove succeeds");
    assert!(removed, "the row was removed");
    let rows = db
        .list_playlist_videos(playlist_id)
        .await
        .expect("list succeeds");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].position, 0, "the remaining row is renumbered dense");

    db.clear_playlist(playlist_id)
        .await
        .expect("clear succeeds");
    let rows = db
        .list_playlist_videos(playlist_id)
        .await
        .expect("list succeeds");
    assert!(rows.is_empty(), "clear removes every row");

    test_db.drop_schema().await;
}
