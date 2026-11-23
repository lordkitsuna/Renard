//! Tests for the subscriptions repository (require a test database).

use crate::TestDb;

#[tokio::test]
#[ignore = "requires test database"]
async fn subscribe_is_idempotent() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let user = db
        .create_user("alice", "hash", true)
        .await
        .expect("create succeeds");

    db.subscribe(user.id, "youtube", "UC01234567890123456789AB")
        .await
        .expect("first subscribe succeeds");
    db.subscribe(user.id, "youtube", "UC01234567890123456789AB")
        .await
        .expect("second subscribe succeeds");

    let rows = db
        .list_subscriptions(user.id, "youtube")
        .await
        .expect("list succeeds");
    assert_eq!(rows.len(), 1, "the duplicate is not stored twice");

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn unsubscribe_reports_whether_removed() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let user = db
        .create_user("alice", "hash", true)
        .await
        .expect("create succeeds");

    let removed = db
        .unsubscribe(user.id, "youtube", "UC01234567890123456789AB")
        .await
        .expect("unsubscribe succeeds");
    assert!(!removed, "nothing to remove");

    db.subscribe(user.id, "youtube", "UC01234567890123456789AB")
        .await
        .expect("subscribe succeeds");
    let removed = db
        .unsubscribe(user.id, "youtube", "UC01234567890123456789AB")
        .await
        .expect("unsubscribe succeeds");
    assert!(removed, "the stored row is removed");

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn is_subscribed_reflects_state() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let user = db
        .create_user("alice", "hash", true)
        .await
        .expect("create succeeds");

    assert!(
        !db.is_subscribed(user.id, "youtube", "UC01234567890123456789AB")
            .await
            .expect("lookup succeeds"),
        "not subscribed before subscribing"
    );
    db.subscribe(user.id, "youtube", "UC01234567890123456789AB")
        .await
        .expect("subscribe succeeds");
    assert!(
        db.is_subscribed(user.id, "youtube", "UC01234567890123456789AB")
            .await
            .expect("lookup succeeds"),
        "subscribed after subscribing"
    );

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn list_is_per_user_and_per_service() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let alice = db
        .create_user("alice", "hash", true)
        .await
        .expect("create succeeds");
    let bob = db
        .create_user("bob", "hash", false)
        .await
        .expect("create succeeds");

    db.subscribe(alice.id, "youtube", "UC01234567890123456789AB")
        .await
        .expect("subscribe succeeds");
    db.subscribe(alice.id, "other", "UC98765432101234567890CD")
        .await
        .expect("subscribe succeeds");
    db.subscribe(bob.id, "youtube", "UC98765432101234567890CD")
        .await
        .expect("subscribe succeeds");

    let alice_youtube = db
        .list_subscriptions(alice.id, "youtube")
        .await
        .expect("list succeeds");
    assert_eq!(alice_youtube.len(), 1, "only alice's youtube channel");
    assert_eq!(alice_youtube[0].channel_id, "UC01234567890123456789AB");

    let alice_other = db
        .list_subscriptions(alice.id, "other")
        .await
        .expect("list succeeds");
    assert_eq!(
        alice_other.len(),
        1,
        "alice's other-service channel is listed"
    );

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn import_replace_and_merge() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let user = db
        .create_user("alice", "hash", true)
        .await
        .expect("create succeeds");
    db.subscribe(user.id, "youtube", "UC01234567890123456789AB")
        .await
        .expect("subscribe succeeds");

    let inserted = db
        .import_subscriptions(
            user.id,
            "youtube",
            &[
                "UC11111111111111111111".to_string(),
                "UC22222222222222222222".to_string(),
            ],
            true,
        )
        .await
        .expect("replace import succeeds");
    assert_eq!(inserted, 2, "both new rows are inserted");
    let rows = db
        .list_subscriptions(user.id, "youtube")
        .await
        .expect("list succeeds");
    assert_eq!(rows.len(), 2, "the previous subscription is replaced");

    let inserted = db
        .import_subscriptions(
            user.id,
            "youtube",
            &["UC33333333333333333333".to_string()],
            false,
        )
        .await
        .expect("merge import succeeds");
    assert_eq!(inserted, 1, "the new row is inserted");
    let rows = db
        .list_subscriptions(user.id, "youtube")
        .await
        .expect("list succeeds");
    assert_eq!(rows.len(), 3, "merge keeps the existing rows");

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn set_meta_roundtrip() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let user = db
        .create_user("alice", "hash", true)
        .await
        .expect("create succeeds");
    db.subscribe(user.id, "youtube", "UC01234567890123456789AB")
        .await
        .expect("subscribe succeeds");

    db.set_subscription_meta(
        user.id,
        "youtube",
        "UC01234567890123456789AB",
        "Some channel",
        Some("https://example.com/avatar.png"),
        true,
    )
    .await
    .expect("update succeeds");

    let rows = db
        .list_subscriptions(user.id, "youtube")
        .await
        .expect("list succeeds");
    assert_eq!(rows.len(), 1);
    assert_eq!(
        rows[0].name.as_deref(),
        Some("Some channel"),
        "the name is stored"
    );
    assert_eq!(
        rows[0].avatar_url.as_deref(),
        Some("https://example.com/avatar.png"),
        "the avatar is stored"
    );
    assert!(rows[0].verified, "the verified flag is stored");

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn deleting_user_cascades_subscriptions() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let user = db
        .create_user("alice", "hash", true)
        .await
        .expect("create succeeds");
    db.subscribe(user.id, "youtube", "UC01234567890123456789AB")
        .await
        .expect("subscribe succeeds");

    db.delete_user(user.id).await.expect("delete succeeds");
    let remaining = sqlx::query_scalar::<_, i64>("SELECT count(*) FROM subscriptions")
        .fetch_one(&db.pool)
        .await
        .expect("count succeeds");
    assert_eq!(
        remaining, 0,
        "the subscription row is removed with the user"
    );

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn twitch_follow_stores_handle_and_stays_out_of_youtube_list() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let user = db
        .create_user("alice", "hash", true)
        .await
        .expect("create succeeds");

    db.subscribe_twitch(user.id, "12826", "Twitch", "twitch")
        .await
        .expect("twitch follow succeeds");
    db.subscribe_twitch(user.id, "12826", "Twitch", "twitch")
        .await
        .expect("second follow succeeds");

    let rows = db
        .list_subscriptions(user.id, "twitch")
        .await
        .expect("list succeeds");
    assert_eq!(rows.len(), 1, "the duplicate is not stored twice");
    assert_eq!(rows[0].channel_id, "12826");
    assert_eq!(rows[0].name.as_deref(), Some("Twitch"));
    assert_eq!(rows[0].handle.as_deref(), Some("twitch"));

    let youtube = db
        .list_subscriptions(user.id, "youtube")
        .await
        .expect("list succeeds");
    assert!(youtube.is_empty(), "the follow is not a YouTube row");

    let removed = db
        .unsubscribe(user.id, "twitch", "12826")
        .await
        .expect("unsubscribe succeeds");
    assert!(removed, "the stored follow is removed");

    test_db.drop_schema().await;
}
