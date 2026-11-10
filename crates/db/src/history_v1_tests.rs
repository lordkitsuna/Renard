//! Tests for the v1 watch-history repository (require a test database).

use crate::{DbError, TestDb, WatchV1};

/// Every input field round-trips, including the exact added_date epoch millis.
#[tokio::test]
#[ignore = "requires test database"]
async fn v1_watch_upsert_and_get_round_trip() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let alice = db
        .create_user("alice", "hash", true)
        .await
        .expect("create alice succeeds");

    let watch = WatchV1 {
        video_id: "dQw4w9WgXcQ".to_string(),
        title: Some("A title".to_string()),
        thumbnail_url: Some("https://img/video.jpg".to_string()),
        duration: Some(300),
        upload_date: Some(1_600_000_000_000),
        uploader_channel_id: Some("UC0000".to_string()),
        uploader_name: Some("An uploader".to_string()),
        uploader_avatar: Some("https://img/uploader.jpg".to_string()),
        uploader_verified: true,
        watched_state: "watching".to_string(),
        position_millis: Some(42_500),
        added_date: 1_700_000_123_456,
    };
    db.upsert_watch_v1(alice.id, &watch)
        .await
        .expect("upsert succeeds");

    let got = db
        .get_watch_v1(alice.id, "dQw4w9WgXcQ")
        .await
        .expect("get succeeds")
        .expect("the watch exists");
    assert_eq!(got.video_id, "dQw4w9WgXcQ", "the video id round-trips");
    assert_eq!(
        got.title.as_deref(),
        Some("A title"),
        "the title round-trips"
    );
    assert_eq!(
        got.thumbnail_url.as_deref(),
        Some("https://img/video.jpg"),
        "the thumbnail round-trips"
    );
    assert_eq!(got.duration, Some(300), "the duration round-trips");
    assert_eq!(
        got.upload_date,
        Some(1_600_000_000_000),
        "the upload date round-trips"
    );
    assert_eq!(
        got.uploader_channel_id.as_deref(),
        Some("UC0000"),
        "the uploader channel id round-trips"
    );
    assert_eq!(
        got.uploader_name.as_deref(),
        Some("An uploader"),
        "the uploader name round-trips"
    );
    assert_eq!(
        got.uploader_avatar.as_deref(),
        Some("https://img/uploader.jpg"),
        "the uploader avatar round-trips"
    );
    assert!(got.uploader_verified, "the uploader flag round-trips");
    assert_eq!(got.watched_state, "watching", "the state round-trips");
    assert_eq!(
        got.position_millis,
        Some(42_500),
        "the position is stored as given"
    );
    assert_eq!(
        got.added_date, 1_700_000_123_456,
        "added_date round-trips as exact epoch millis"
    );
}

fn watch(video_id: &str, state: &str, position_millis: Option<i64>, added_date: i64) -> WatchV1 {
    WatchV1 {
        video_id: video_id.to_string(),
        title: Some("A title".to_string()),
        thumbnail_url: Some("https://img/video.jpg".to_string()),
        duration: Some(100),
        upload_date: Some(1_600_000_000_000),
        uploader_channel_id: Some("UC0000".to_string()),
        uploader_name: Some("An uploader".to_string()),
        uploader_avatar: Some("https://img/uploader.jpg".to_string()),
        uploader_verified: false,
        watched_state: state.to_string(),
        position_millis,
        added_date,
    }
}

#[tokio::test]
#[ignore = "requires test database"]
async fn v1_watch_upsert_replaces_existing() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let alice = db
        .create_user("alice", "hash", true)
        .await
        .expect("create alice succeeds");

    let first = watch("repl1", "watching", Some(1_000), 1_700_000_000_100);
    db.upsert_watch_v1(alice.id, &first)
        .await
        .expect("first upsert succeeds");
    let second = WatchV1 {
        title: Some("A new title".to_string()),
        duration: Some(200),
        uploader_name: Some("A new uploader".to_string()),
        uploader_verified: true,
        watched_state: "completed".to_string(),
        position_millis: Some(9_000),
        added_date: 1_700_000_000_200,
        ..watch("repl1", "watching", None, 0)
    };
    db.upsert_watch_v1(alice.id, &second)
        .await
        .expect("second upsert succeeds");

    let listed = db
        .list_watch_v1(alice.id, 0, 10, None)
        .await
        .expect("list succeeds");
    assert_eq!(listed.len(), 1, "the upsert keeps one row per video");
    let got = db
        .get_watch_v1(alice.id, "repl1")
        .await
        .expect("get succeeds")
        .expect("the watch exists");
    assert_eq!(
        got.title.as_deref(),
        Some("A new title"),
        "the new title wins"
    );
    assert_eq!(got.duration, Some(200), "the new duration wins");
    assert_eq!(
        got.uploader_name.as_deref(),
        Some("A new uploader"),
        "the new uploader wins"
    );
    assert!(got.uploader_verified, "the new flag wins");
    assert_eq!(got.watched_state, "completed", "the new state wins");
    assert_eq!(got.position_millis, Some(9_000), "the new position wins");
    assert_eq!(got.added_date, 1_700_000_000_200, "the new date wins");
}

#[tokio::test]
#[ignore = "requires test database"]
async fn v1_watch_update_meta_changes_only_metadata() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let alice = db
        .create_user("alice", "hash", true)
        .await
        .expect("create alice succeeds");

    let initial = watch("meta1", "watching", Some(1_000), 1_700_000_000_100);
    db.upsert_watch_v1(alice.id, &initial)
        .await
        .expect("upsert succeeds");

    assert!(
        db.update_watch_meta_v1(
            alice.id,
            "meta1",
            "completed",
            Some(7_000),
            1_700_000_000_900
        )
        .await
        .expect("update succeeds"),
        "the update reports the existing row"
    );
    let got = db
        .get_watch_v1(alice.id, "meta1")
        .await
        .expect("get succeeds")
        .expect("the watch exists");
    assert_eq!(got.watched_state, "completed", "the state changes");
    assert_eq!(got.position_millis, Some(7_000), "the position changes");
    assert_eq!(got.added_date, 1_700_000_000_900, "the date changes");
    assert_eq!(
        got.title.as_deref(),
        Some("A title"),
        "the title is untouched"
    );
    assert_eq!(
        got.thumbnail_url.as_deref(),
        Some("https://img/video.jpg"),
        "the thumbnail is untouched"
    );
    assert_eq!(got.duration, Some(100), "the duration is untouched");
    assert_eq!(
        got.upload_date,
        Some(1_600_000_000_000),
        "the upload date is untouched"
    );
    assert_eq!(
        got.uploader_channel_id.as_deref(),
        Some("UC0000"),
        "the uploader channel is untouched"
    );
    assert_eq!(
        got.uploader_name.as_deref(),
        Some("An uploader"),
        "the uploader is untouched"
    );

    assert!(
        !db.update_watch_meta_v1(alice.id, "missing", "completed", None, 1_700_000_000_900)
            .await
            .expect("update succeeds"),
        "an absent video is not updated"
    );
}

#[tokio::test]
#[ignore = "requires test database"]
async fn v1_watch_list_newest_first_with_paging() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let alice = db
        .create_user("alice", "hash", true)
        .await
        .expect("create alice succeeds");

    db.upsert_watch_v1(alice.id, &watch("old", "watching", None, 1_700_000_000_100))
        .await
        .expect("upsert old succeeds");
    db.upsert_watch_v1(alice.id, &watch("mid", "watching", None, 1_700_000_000_200))
        .await
        .expect("upsert mid succeeds");
    db.upsert_watch_v1(alice.id, &watch("new", "watching", None, 1_700_000_000_300))
        .await
        .expect("upsert new succeeds");

    let all = db
        .list_watch_v1(alice.id, 0, 10, None)
        .await
        .expect("list succeeds");
    assert_eq!(
        all.iter().map(|w| w.video_id.as_str()).collect::<Vec<_>>(),
        ["new", "mid", "old"],
        "newest watched_at first"
    );
    let page = db
        .list_watch_v1(alice.id, 1, 1, None)
        .await
        .expect("list succeeds");
    assert_eq!(
        page.iter().map(|w| w.video_id.as_str()).collect::<Vec<_>>(),
        ["mid"],
        "the middle row is the second page"
    );
    let last = db
        .list_watch_v1(alice.id, 2, 1, None)
        .await
        .expect("list succeeds");
    assert_eq!(
        last.iter().map(|w| w.video_id.as_str()).collect::<Vec<_>>(),
        ["old"],
        "the oldest row is the last page"
    );
    let beyond = db
        .list_watch_v1(alice.id, 3, 10, None)
        .await
        .expect("list succeeds");
    assert!(beyond.is_empty(), "offset past the end lists nothing");
}

#[tokio::test]
#[ignore = "requires test database"]
async fn v1_watch_list_state_filter() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let alice = db
        .create_user("alice", "hash", true)
        .await
        .expect("create alice succeeds");

    db.upsert_watch_v1(alice.id, &watch("pl1", "planned", None, 1_700_000_000_100))
        .await
        .expect("upsert planned succeeds");
    db.upsert_watch_v1(
        alice.id,
        &watch("co1", "completed", None, 1_700_000_000_200),
    )
    .await
    .expect("upsert completed succeeds");
    db.upsert_watch_v1(alice.id, &watch("dr1", "dropped", None, 1_700_000_000_300))
        .await
        .expect("upsert dropped succeeds");

    let completed = db
        .list_watch_v1(alice.id, 0, 10, Some("completed"))
        .await
        .expect("list succeeds");
    assert_eq!(
        completed
            .iter()
            .map(|w| w.video_id.as_str())
            .collect::<Vec<_>>(),
        ["co1"],
        "only the exact state is listed"
    );
    let none = db
        .list_watch_v1(alice.id, 0, 10, Some("watching"))
        .await
        .expect("list succeeds");
    assert!(none.is_empty(), "a state with no rows lists nothing");
}

#[tokio::test]
#[ignore = "requires test database"]
async fn v1_watch_reads_old_record_watch_rows() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let alice = db
        .create_user("alice", "hash", true)
        .await
        .expect("create alice succeeds");

    db.record_watch(
        alice.id,
        "oldOne",
        10,
        Some(100),
        Some("An old title"),
        Some("An old uploader"),
        Some("/channel/old"),
        Some("https://img/old.png"),
    )
    .await
    .expect("record old row succeeds");
    db.record_watch(alice.id, "oldZero", 0, None, None, None, None, None)
        .await
        .expect("record zero row succeeds");

    let old = db
        .get_watch_v1(alice.id, "oldOne")
        .await
        .expect("get succeeds")
        .expect("the old row exists");
    assert_eq!(
        old.watched_state, "watching",
        "old rows read back as watching"
    );
    assert_eq!(
        old.position_millis,
        Some(10_000),
        "the legacy seconds become millis"
    );
    assert!(!old.uploader_verified, "old rows are not verified");
    assert_eq!(old.upload_date, None, "old rows have no upload date");
    assert_eq!(old.uploader_channel_id, None, "old rows have no channel id");
    assert_eq!(old.uploader_avatar, None, "old rows have no avatar");
    assert_eq!(
        old.title.as_deref(),
        Some("An old title"),
        "the title is kept"
    );
    assert_eq!(old.duration, Some(100), "the duration is kept");

    let zero = db
        .get_watch_v1(alice.id, "oldZero")
        .await
        .expect("get succeeds")
        .expect("the zero row exists");
    assert_eq!(
        zero.position_millis, None,
        "a zero legacy position stays absent"
    );
}

#[tokio::test]
#[ignore = "requires test database"]
async fn v1_watch_position_seconds_uses_clamp_position() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let alice = db
        .create_user("alice", "hash", true)
        .await
        .expect("create alice succeeds");

    let watch = WatchV1 {
        duration: Some(100),
        position_millis: Some(500_000),
        ..watch("clamp1", "watching", None, 1_700_000_000_100)
    };
    db.upsert_watch_v1(alice.id, &watch)
        .await
        .expect("upsert succeeds");

    let legacy = db
        .get_watch(alice.id, "clamp1")
        .await
        .expect("get succeeds")
        .expect("the row exists");
    assert_eq!(
        legacy.position_seconds, 100,
        "the stored seconds are clamped to the duration"
    );
    let got = db
        .get_watch_v1(alice.id, "clamp1")
        .await
        .expect("get succeeds")
        .expect("the watch exists");
    assert_eq!(
        got.position_millis,
        Some(500_000),
        "the reported millis stay as given"
    );
}

#[tokio::test]
#[ignore = "requires test database"]
async fn v1_watch_isolated_between_users() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let alice = db
        .create_user("alice", "hash", true)
        .await
        .expect("create alice succeeds");
    let bob = db
        .create_user("bob", "hash", false)
        .await
        .expect("create bob succeeds");

    db.upsert_watch_v1(
        alice.id,
        &watch("iso1", "watching", None, 1_700_000_000_100),
    )
    .await
    .expect("upsert succeeds");

    assert!(
        db.get_watch_v1(bob.id, "iso1")
            .await
            .expect("get succeeds")
            .is_none(),
        "another user's watch is hidden"
    );
    assert!(
        db.list_watch_v1(bob.id, 0, 10, None)
            .await
            .expect("list succeeds")
            .is_empty(),
        "another user's list is empty"
    );
    assert!(
        !db.update_watch_meta_v1(bob.id, "iso1", "dropped", None, 1_700_000_000_200)
            .await
            .expect("update succeeds"),
        "another user's watch cannot be updated"
    );
}

#[tokio::test]
#[ignore = "requires test database"]
async fn v1_watch_deleted_by_existing_delete_and_clear() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let alice = db
        .create_user("alice", "hash", true)
        .await
        .expect("create alice succeeds");

    db.upsert_watch_v1(
        alice.id,
        &watch("del1", "watching", None, 1_700_000_000_100),
    )
    .await
    .expect("upsert del1 succeeds");
    db.upsert_watch_v1(
        alice.id,
        &watch("del2", "watching", None, 1_700_000_000_200),
    )
    .await
    .expect("upsert del2 succeeds");

    assert!(
        db.delete_watch(alice.id, "del1")
            .await
            .expect("delete succeeds"),
        "the existing delete removes the row"
    );
    assert!(
        db.get_watch_v1(alice.id, "del1")
            .await
            .expect("get succeeds")
            .is_none(),
        "the deleted row is gone"
    );
    assert!(
        db.get_watch_v1(alice.id, "del2")
            .await
            .expect("get succeeds")
            .is_some(),
        "the other row survives the single delete"
    );

    db.clear_history(alice.id).await.expect("clear succeeds");
    let listed = db
        .list_watch_v1(alice.id, 0, 10, None)
        .await
        .expect("list succeeds");
    assert!(listed.is_empty(), "the clear removes every row");
}

/// An `added_date` outside the timestamp range is an error, not a panic.
#[tokio::test]
#[ignore = "requires test database"]
async fn at_epoch_millis_out_of_range_is_error_not_panic() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let alice = db
        .create_user("alice", "hash", true)
        .await
        .expect("create alice succeeds");

    let watch = WatchV1 {
        video_id: "dQw4w9WgXcQ".to_string(),
        title: Some("A title".to_string()),
        thumbnail_url: None,
        duration: None,
        upload_date: None,
        uploader_channel_id: None,
        uploader_name: None,
        uploader_avatar: None,
        uploader_verified: false,
        watched_state: "watching".to_string(),
        position_millis: None,
        added_date: i64::MAX,
    };
    let result = db.upsert_watch_v1(alice.id, &watch).await;
    assert!(
        matches!(result, Err(DbError::InvalidInput("added_date"))),
        "the out-of-range value is an error, not a panic"
    );
}
