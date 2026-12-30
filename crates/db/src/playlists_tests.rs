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

/// Removing a video renumbers the rest dense whatever order the rows are
/// stored in: rows written last-position-first (as after edits and
/// vacuums) used to make the in-place shift hit the primary key.
#[tokio::test]
#[ignore = "requires test database"]
async fn playlist_remove_renumbers_rows_stored_in_any_order() {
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
    for position in (0..5_i64).rev() {
        sqlx::query(
            "INSERT INTO playlist_videos (playlist_id, position, video_id) VALUES ($1, $2, $3)",
        )
        .bind(playlist_id)
        .bind(position)
        .bind(format!("video{position:04}"))
        .execute(db.pool())
        .await
        .expect("the seed row is stored");
    }

    let removed = db
        .remove_playlist_video_at(playlist_id, 1)
        .await
        .expect("remove succeeds");
    assert!(removed, "the row was removed");
    let rows = db
        .list_playlist_videos(playlist_id)
        .await
        .expect("list succeeds");
    let positions: Vec<i64> = rows.iter().map(|row| row.position).collect();
    let ids: Vec<&str> = rows.iter().map(|row| row.video_id.as_str()).collect();
    assert_eq!(positions, vec![0, 1, 2, 3], "the positions stay dense");
    assert_eq!(
        ids,
        vec!["video0000", "video0002", "video0003", "video0004"],
        "the order is kept: {ids:?}"
    );

    test_db.drop_schema().await;
}

/// A batch lands after the current last position, in input order, and an
/// empty batch adds nothing.
#[tokio::test]
#[ignore = "requires test database"]
async fn a_batch_appends_after_the_last_position_in_order() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let user = db
        .create_user("alice", "hash", false)
        .await
        .expect("create user succeeds");
    let playlist_id = db
        .create_playlist(user.id, "Mix")
        .await
        .expect("create playlist succeeds");
    let video = |id: &str| crate::PlaylistVideoInput {
        video_id: id.to_string(),
        title: Some(format!("title {id}")),
        uploader_name: None,
        uploader_url: None,
        thumbnail_url: None,
        duration: Some(1),
    };

    db.add_playlist_videos(playlist_id, &[video("first")])
        .await
        .expect("first add succeeds");
    let batch = [video("second"), video("third"), video("second")];
    let added = db
        .add_playlist_videos(playlist_id, &batch)
        .await
        .expect("batch add succeeds");
    assert_eq!(added, 3, "every video of the batch is inserted");
    let none = db
        .add_playlist_videos(playlist_id, &[])
        .await
        .expect("empty add succeeds");
    assert_eq!(none, 0, "an empty batch inserts nothing");

    let rows = db
        .list_playlist_videos(playlist_id)
        .await
        .expect("list succeeds");
    let stored: Vec<(i64, &str, Option<&str>)> = rows
        .iter()
        .map(|row| (row.position, row.video_id.as_str(), row.title.as_deref()))
        .collect();
    assert_eq!(
        stored,
        vec![
            (0, "first", Some("title first")),
            (1, "second", Some("title second")),
            (2, "third", Some("title third")),
            (3, "second", Some("title second")),
        ],
        "the batch follows the stored video, in input order"
    );

    test_db.drop_schema().await;
}

/// decisions-d: a user keeps at most `MAX_USER_PLAYLISTS` playlists,
/// through both create paths; other users are not affected.
#[tokio::test]
#[ignore = "requires test database"]
async fn playlists_per_user_are_capped() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let alice = db
        .create_user("alice", "hash", false)
        .await
        .expect("create user succeeds");
    let bob = db
        .create_user("bob", "hash", false)
        .await
        .expect("create user succeeds");
    sqlx::query(
        "INSERT INTO playlists (user_id, service, name) \
         SELECT $1, 'youtube', 'p' || n FROM generate_series(2, $2) AS n",
    )
    .bind(alice.id)
    .bind(crate::MAX_USER_PLAYLISTS)
    .execute(db.pool())
    .await
    .expect("all but one playlist are stored directly");
    db.create_playlist(alice.id, "last")
        .await
        .expect("the playlist at the limit is created");
    let refused = db.create_playlist(alice.id, "one more").await;
    assert!(
        matches!(refused, Err(crate::DbError::LimitReached(_))),
        "the playlist beyond the limit is refused: {refused:?}"
    );
    let refused = db.create_playlist_v1(alice.id, "one more", "", None).await;
    assert!(
        matches!(refused, Err(crate::DbError::LimitReached(_))),
        "the v1 path is refused too: {refused:?}"
    );
    let count = sqlx::query_scalar::<_, i64>("SELECT count(*) FROM playlists WHERE user_id = $1")
        .bind(alice.id)
        .fetch_one(db.pool())
        .await
        .expect("count succeeds");
    assert_eq!(
        count,
        crate::MAX_USER_PLAYLISTS,
        "nothing beyond the limit is stored"
    );
    db.create_playlist_v1(bob.id, "mine", "", None)
        .await
        .expect("another user still creates playlists");
    test_db.drop_schema().await;
}
