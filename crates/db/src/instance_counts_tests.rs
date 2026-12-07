use crate::TestDb;

#[tokio::test]
#[ignore = "requires test database"]
async fn counts_follow_the_rows() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let empty = db.instance_counts().await.expect("counts");
    assert_eq!(empty.users, 0);
    assert!(empty.database_bytes > 0, "the database has a size");
    let alice = db
        .create_user("alice", "hash", true)
        .await
        .expect("user")
        .id;
    db.subscribe(alice, "youtube", "UCa")
        .await
        .expect("subscribe");
    db.subscribe(alice, "youtube", "UCb")
        .await
        .expect("subscribe");
    let id = db.create_playlist(alice, "P").await.expect("playlist");
    let counts = db.instance_counts().await.expect("counts");
    assert_eq!(counts.users, 1);
    assert_eq!(counts.youtube_subscriptions, 2);
    assert_eq!(counts.twitch_follows, 0);
    assert_eq!(counts.playlists, 1);
    assert_eq!(counts.playlist_videos, 0);
    let _ = id;
    test_db.drop_schema().await;
}
