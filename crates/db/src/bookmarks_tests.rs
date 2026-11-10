//! Tests for the playlist-bookmark repository (require a test database).

use crate::Bookmark;
use crate::TestDb;

fn bookmark(playlist_id: &str, title: &str) -> Bookmark {
    Bookmark {
        playlist_id: playlist_id.to_string(),
        title: title.to_string(),
        description: String::new(),
        thumbnail_url: None,
        video_count: None,
        uploader_channel_id: None,
        uploader_name: "Uploader".to_string(),
        uploader_avatar: None,
        uploader_verified: false,
    }
}

#[tokio::test]
#[ignore = "requires test database"]
async fn bookmark_upsert_get_list_delete() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let user = db
        .create_user("alice", "hash", true)
        .await
        .expect("create succeeds");

    let first = bookmark("PL1", "Mixtape");
    db.upsert_bookmark(user.id, &first)
        .await
        .expect("upsert succeeds");
    db.upsert_bookmark(user.id, &bookmark("PL2", "Second"))
        .await
        .expect("upsert succeeds");

    let listed = db.list_bookmarks(user.id).await.expect("list succeeds");
    assert_eq!(listed.len(), 2, "both bookmarks are listed");
    assert_eq!(
        listed[0].playlist_id, "PL2",
        "the newest bookmark comes first"
    );
    assert_eq!(
        listed[1].playlist_id, "PL1",
        "the older bookmark comes after"
    );

    let got = db
        .get_bookmark(user.id, "PL1")
        .await
        .expect("get succeeds")
        .expect("the bookmark exists");
    assert_eq!(got.playlist_id, "PL1", "the playlist id round-trips");
    assert_eq!(got.title, "Mixtape", "the title round-trips");
    assert_eq!(
        got.uploader_name, "Uploader",
        "the uploader name round-trips"
    );

    let mut updated = bookmark("PL1", "Renamed");
    updated.description = "New description".to_string();
    updated.thumbnail_url = Some("https://img/b.jpg".to_string());
    updated.video_count = Some(7);
    updated.uploader_channel_id = Some("UCb".to_string());
    updated.uploader_name = "New Uploader".to_string();
    updated.uploader_avatar = Some("https://img/av.jpg".to_string());
    updated.uploader_verified = true;
    db.upsert_bookmark(user.id, &updated)
        .await
        .expect("upsert succeeds");
    let got = db
        .get_bookmark(user.id, "PL1")
        .await
        .expect("get succeeds")
        .expect("the bookmark exists");
    assert_eq!(got.title, "Renamed", "the upsert changes the title");
    assert_eq!(
        got.description, "New description",
        "the upsert changes the description"
    );
    assert_eq!(
        got.thumbnail_url.as_deref(),
        Some("https://img/b.jpg"),
        "the upsert changes the thumbnail"
    );
    assert_eq!(
        got.video_count,
        Some(7),
        "the upsert changes the video count"
    );
    assert_eq!(
        got.uploader_channel_id.as_deref(),
        Some("UCb"),
        "the upsert changes the uploader channel id"
    );
    assert_eq!(
        got.uploader_name, "New Uploader",
        "the upsert changes the uploader name"
    );
    assert_eq!(
        got.uploader_avatar.as_deref(),
        Some("https://img/av.jpg"),
        "the upsert changes the uploader avatar"
    );
    assert!(
        got.uploader_verified,
        "the upsert changes the verified flag"
    );
    let listed = db.list_bookmarks(user.id).await.expect("list succeeds");
    assert_eq!(listed.len(), 2, "the upsert keeps one row per playlist");
    assert_eq!(
        listed[0].playlist_id, "PL2",
        "the upsert does not re-add the bookmark at the top"
    );

    assert!(
        db.delete_bookmark(user.id, "PL1")
            .await
            .expect("delete succeeds"),
        "the bookmark is deleted"
    );
    assert!(
        !db.delete_bookmark(user.id, "PL1")
            .await
            .expect("delete succeeds"),
        "a deleted bookmark cannot be deleted again"
    );
    assert!(
        db.get_bookmark(user.id, "PL1")
            .await
            .expect("get succeeds")
            .is_none(),
        "a deleted bookmark is gone"
    );
}

#[tokio::test]
#[ignore = "requires test database"]
async fn bookmark_isolated_between_users() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let alice = db
        .create_user("alice", "hash", true)
        .await
        .expect("create succeeds");
    let bob = db
        .create_user("bob", "hash", true)
        .await
        .expect("create succeeds");

    db.upsert_bookmark(alice.id, &bookmark("PL1", "Alice's mix"))
        .await
        .expect("upsert succeeds");

    assert!(
        db.get_bookmark(bob.id, "PL1")
            .await
            .expect("get succeeds")
            .is_none(),
        "bob does not see alice's bookmark"
    );
    assert!(
        db.list_bookmarks(bob.id)
            .await
            .expect("list succeeds")
            .is_empty(),
        "bob's listing is empty"
    );

    db.upsert_bookmark(bob.id, &bookmark("PL1", "Bob's mix"))
        .await
        .expect("upsert succeeds");
    let alice_view = db
        .get_bookmark(alice.id, "PL1")
        .await
        .expect("get succeeds")
        .expect("alice's bookmark exists");
    assert_eq!(
        alice_view.title, "Alice's mix",
        "bob's upsert does not touch alice's bookmark"
    );
    let bob_view = db
        .get_bookmark(bob.id, "PL1")
        .await
        .expect("get succeeds")
        .expect("bob's bookmark exists");
    assert_eq!(bob_view.title, "Bob's mix", "bob keeps his own bookmark");
}

#[tokio::test]
#[ignore = "requires test database"]
async fn bookmark_cascades_on_user_delete() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let alice = db
        .create_user("alice", "hash", true)
        .await
        .expect("create succeeds");

    db.upsert_bookmark(alice.id, &bookmark("PL1", "Mixtape"))
        .await
        .expect("upsert succeeds");

    assert!(
        db.delete_user(alice.id).await.expect("delete succeeds"),
        "the user is deleted"
    );
    let rows = sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM playlist_bookmarks")
        .fetch_one(db.pool())
        .await
        .expect("count succeeds");
    assert_eq!(rows, 0, "deleting the user removes their bookmarks");
}
