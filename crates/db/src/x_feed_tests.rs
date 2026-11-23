//! Tests for the /x feed store (db tests require a test database).

use crate::TestDb;
use crate::feed_store::FeedItemRow;

fn item(video_id: &str) -> FeedItemRow {
    FeedItemRow {
        video_id: video_id.to_string(),
        uploaded_ms: 1000,
        payload: serde_json::json!({ "title": video_id }),
    }
}

#[tokio::test]
#[ignore = "requires test database"]
async fn x_feed_matches_service_and_channel_together() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let user = db
        .create_user("alice", "hash", true)
        .await
        .expect("create succeeds");

    // The user follows the Twitch channel with id "77"; a YouTube channel
    // shares the same channel_id string. Only the Twitch pair is followed,
    // so only its items may appear.
    db.subscribe_twitch(user.id, "77", "Twitch A", "tw_a")
        .await
        .expect("follow succeeds");
    db.upsert_feed_items("77", &[item("yt-1")])
        .await
        .expect("youtube item stored");
    sqlx::query(
        "INSERT INTO feed_items (service, channel_id, video_id, uploaded_ms, payload) \
         VALUES ('twitch', $1, $2, 1000, $3)",
    )
    .bind("77")
    .bind("tw-1")
    .bind(serde_json::json!({ "title": "tw-1" }))
    .execute(db.pool())
    .await
    .expect("twitch item stored");

    let rows = db
        .x_feed(user.id, &[], None, None, 50)
        .await
        .expect("feed query succeeds");
    let ids: Vec<&str> = rows.iter().map(|row| row.video_id.as_str()).collect();
    assert_eq!(ids, ["tw-1"], "only the followed service/channel matches");

    // The channels filter is service-correct too.
    let rows = db
        .x_feed(
            user.id,
            &[("youtube".to_string(), "77".to_string())],
            None,
            None,
            50,
        )
        .await
        .expect("feed query succeeds");
    assert!(
        rows.is_empty(),
        "the filter cannot unlock a non-followed pair"
    );

    let rows = db
        .x_feed(
            user.id,
            &[("twitch".to_string(), "77".to_string())],
            None,
            None,
            50,
        )
        .await
        .expect("feed query succeeds");
    assert_eq!(rows.len(), 1, "the followed pair passes the filter");

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn x_subscriptions_include_twitch_handle() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let user = db
        .create_user("alice", "hash", true)
        .await
        .expect("create succeeds");

    db.subscribe(user.id, "youtube", "UC01234567890123456789AB")
        .await
        .expect("subscribe succeeds");
    db.subscribe_twitch(user.id, "12826", "Twitch", "twitch")
        .await
        .expect("follow succeeds");

    let rows = db
        .x_subscriptions(user.id)
        .await
        .expect("subscriptions query succeeds");
    assert_eq!(rows.len(), 2, "both services are listed");
    let youtube = rows
        .iter()
        .find(|row| row.service == "youtube")
        .expect("the youtube row is listed");
    assert_eq!(youtube.handle, None, "youtube rows have no handle");
    let twitch = rows
        .iter()
        .find(|row| row.service == "twitch")
        .expect("the twitch row is listed");
    assert_eq!(twitch.channel_id, "12826");
    assert_eq!(twitch.handle.as_deref(), Some("twitch"));

    test_db.drop_schema().await;
}
