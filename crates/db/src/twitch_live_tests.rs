//! Database tests for the Twitch live-state table and its queries (step
//! sources-2b2b). They need the test database, so every test is `#[ignore]`;
//! run them with `cargo test -- --ignored`.

use std::collections::HashMap;

use uuid::Uuid;

use crate::{
    Db, TestDb, TwitchLiveStatus, twitch_apply_round, twitch_follow_channels, twitch_live_flags,
    twitch_live_for_user,
};

/// A Twitch channel id; only its shape matters here.
const CH1: &str = "100000001";
const CH2: &str = "100000002";
const CH3: &str = "100000003";

fn live(channel_id: &str, title: &str, viewers: i64, started_ms: i64) -> TwitchLiveStatus {
    TwitchLiveStatus {
        channel_id: channel_id.to_string(),
        live: true,
        title: Some(title.to_string()),
        viewers: Some(viewers),
        started_ms: Some(started_ms),
        ..Default::default()
    }
}

fn offline(channel_id: &str) -> TwitchLiveStatus {
    TwitchLiveStatus {
        channel_id: channel_id.to_string(),
        live: false,
        ..Default::default()
    }
}

async fn user(db: &Db, name: &str) -> Uuid {
    db.create_user(name, "hash", false)
        .await
        .expect("the user is created")
        .id
}

/// Fallback logins (channel id -> login) for a set of ids, as the poller
/// would pass them.
fn logins(ids: &[&str]) -> HashMap<String, String> {
    ids.iter()
        .map(|id| ((*id).to_string(), (*id).to_string()))
        .collect()
}

/// Applies one poll round through a transaction, like the poller does.
async fn apply_round(
    db: &Db,
    statuses: &[TwitchLiveStatus],
    fallback_logins: &HashMap<String, String>,
) {
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock after the epoch")
        .as_millis()
        .try_into()
        .expect("clock in i64 range");
    let mut tx = db.pool().begin().await.expect("transaction begins");
    twitch_apply_round(&mut tx, statuses, fallback_logins, now_ms)
        .await
        .expect("round applies");
    tx.commit().await.expect("round commits");
}

/// Seeds follows so the poller's feed items satisfy feed_items' foreign key.
async fn seed_follows(db: &Db, user_id: Uuid, ids: &[&str]) {
    for id in ids {
        db.subscribe_twitch(user_id, id, id, id)
            .await
            .expect("follow inserts");
    }
}

#[tokio::test]
#[ignore = "requires test database"]
async fn going_live_then_offline_then_relive_writes_one_feed_item_per_stream() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let user_id = user(db, "livecycle").await;
    seed_follows(db, user_id, &[CH1]).await;

    // Round 1: the channel is live. The row exists and one feed item lands.
    apply_round(db, &[live(CH1, "First stream", 10, 1_000)], &logins(&[CH1])).await;
    let rows = twitch_live_for_user(db.pool(), user_id)
        .await
        .expect("query");
    assert_eq!(rows.len(), 1, "the channel is live");
    assert_eq!(rows[0].title, "First stream");
    assert_eq!(rows[0].viewers, 10);
    let items = sqlx::query_as::<_, (String, String, i64)>(
        "SELECT video_id, channel_id, uploaded_ms FROM feed_items \
         WHERE service = 'twitch' AND channel_id = $1 ORDER BY uploaded_ms",
    )
    .bind(CH1)
    .fetch_all(db.pool())
    .await
    .expect("feed items query");
    assert_eq!(
        items,
        vec![("live-1000".to_string(), CH1.to_string(), 1_000)]
    );

    // Round 2: still live with new counts. The row updates, no second item.
    apply_round(db, &[live(CH1, "Still going", 42, 1_000)], &logins(&[CH1])).await;
    let rows = twitch_live_for_user(db.pool(), user_id)
        .await
        .expect("query");
    assert_eq!(rows[0].title, "Still going");
    assert_eq!(rows[0].viewers, 42);
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM feed_items WHERE service = 'twitch'")
        .fetch_one(db.pool())
        .await
        .expect("count query");
    assert_eq!(count, 1, "a continuation does not post again");

    // Round 3: offline. The row disappears; the feed item stays.
    apply_round(db, &[offline(CH1)], &logins(&[CH1])).await;
    let rows = twitch_live_for_user(db.pool(), user_id)
        .await
        .expect("query");
    assert!(rows.is_empty(), "the channel is no longer live");
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM feed_items WHERE service = 'twitch'")
        .fetch_one(db.pool())
        .await
        .expect("count query");
    assert_eq!(count, 1);

    // Round 4: live again with a new started_at. New row, second feed item.
    apply_round(db, &[live(CH1, "Second stream", 7, 2_000)], &logins(&[CH1])).await;
    let rows = twitch_live_for_user(db.pool(), user_id)
        .await
        .expect("query");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].started_ms, 2_000);
    let ids: Vec<String> = sqlx::query_scalar::<_, String>(
        "SELECT video_id FROM feed_items WHERE service = 'twitch' ORDER BY uploaded_ms",
    )
    .bind(CH1)
    .fetch_all(db.pool())
    .await
    .expect("video ids query");
    assert_eq!(ids, vec!["live-1000".to_string(), "live-2000".to_string()]);
}

#[tokio::test]
#[ignore = "requires test database"]
async fn start_without_started_ms_keeps_the_first_one_across_rounds() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let user_id = user(db, "nofallback").await;
    seed_follows(db, user_id, &[CH1]).await;

    // A start where the API gave no started_at: the round's timestamp lands.
    apply_round(
        db,
        &[TwitchLiveStatus {
            channel_id: CH1.to_string(),
            live: true,
            title: Some("No start".to_string()),
            viewers: Some(5),
            started_ms: None,
            ..Default::default()
        }],
        &logins(&[CH1]),
    )
    .await;
    let rows = twitch_live_for_user(db.pool(), user_id)
        .await
        .expect("query");
    let first_started = rows[0].started_ms;
    assert!(first_started > 0);

    // A later status without started_at keeps it: the stream did not restart.
    apply_round(
        db,
        &[TwitchLiveStatus {
            channel_id: CH1.to_string(),
            live: true,
            title: Some("No start again".to_string()),
            viewers: Some(6),
            started_ms: None,
            ..Default::default()
        }],
        &logins(&[CH1]),
    )
    .await;
    let rows = twitch_live_for_user(db.pool(), user_id)
        .await
        .expect("query");
    assert_eq!(rows[0].started_ms, first_started, "the start is stable");
    assert_eq!(rows[0].viewers, 6, "the counts do update");
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM feed_items WHERE service = 'twitch'")
        .fetch_one(db.pool())
        .await
        .expect("count query");
    assert_eq!(count, 1, "and still one feed item");
}

#[tokio::test]
#[ignore = "requires test database"]
async fn follows_are_deduped_and_channels_without_handle_are_skipped() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let user_id = user(db, "dedupe").await;
    let other_id = user(db, "dedupe2").await;
    db.subscribe_twitch(user_id, CH1, "Chan one", "chan_one")
        .await
        .expect("twitch follow");
    db.subscribe_twitch(other_id, CH1, "Chan one again", "chan_one")
        .await
        .expect("twitch follow");
    db.subscribe_twitch(other_id, CH2, "No handle", "")
        .await
        .expect("twitch follow");
    // A YouTube follow never reaches the Twitch poller.
    db.subscribe(user_id, "youtube", "UC01234567890123456789AB")
        .await
        .expect("youtube follow");

    let follows = twitch_follow_channels(db.pool()).await.expect("query");
    let mut pairs: Vec<(String, String)> = follows
        .iter()
        .map(|f| (f.channel_id.clone(), f.login.clone()))
        .collect();
    pairs.sort();
    assert_eq!(pairs, vec![(CH1.to_string(), "chan_one".to_string())]);
}

#[tokio::test]
#[ignore = "requires test database"]
async fn live_rows_are_scoped_per_user_and_ordered_by_viewers() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let alice = user(db, "alice").await;
    let bob = user(db, "bob").await;
    seed_follows(db, alice, &[CH1, CH2]).await;
    seed_follows(db, bob, &[CH3]).await;

    apply_round(
        db,
        &[
            live(CH1, "Small", 5, 1_000),
            live(CH2, "Big", 100, 2_000),
            live(CH3, "Bob's stream", 50, 3_000),
        ],
        &logins(&[CH1, CH2, CH3]),
    )
    .await;

    let alices = twitch_live_for_user(db.pool(), alice).await.expect("query");
    let ids: Vec<&str> = alices.iter().map(|r| r.channel_id.as_str()).collect();
    assert_eq!(ids, vec![CH2, CH1], "busiest first");
    let bobs = twitch_live_for_user(db.pool(), bob).await.expect("query");
    assert_eq!(bobs.len(), 1);
    assert_eq!(bobs[0].channel_id, CH3);
    assert_eq!(bobs[0].title, "Bob's stream");

    let mut flags = twitch_live_flags(db.pool(), &[CH1.to_string(), CH2.to_string()])
        .await
        .expect("flags query");
    flags.sort_by(|a, b| a.channel_id.cmp(&b.channel_id));
    let ids: Vec<&str> = flags.iter().map(|r| r.channel_id.as_str()).collect();
    assert_eq!(ids, vec![CH1, CH2], "the third channel is not followed");
    assert_eq!(flags[0].viewers, 5);
    assert_eq!(flags[0].started_ms, 1_000);
    assert_eq!(flags[1].started_ms, 2_000);
}

#[tokio::test]
#[ignore = "requires test database"]
async fn live_flags_only_contain_live_channels() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let user_id = user(db, "flagged").await;
    seed_follows(db, user_id, &[CH1, CH2]).await;

    apply_round(db, &[live(CH1, "On air", 3, 1_000)], &logins(&[CH1])).await;
    let flags = twitch_live_flags(db.pool(), &[CH1.to_string(), CH2.to_string()])
        .await
        .expect("flags query");
    assert_eq!(flags.len(), 1, "only the live channel is flagged");
    assert_eq!(flags[0].channel_id, CH1);
    assert_eq!(flags[0].login, CH1);
    assert!(
        twitch_live_flags(db.pool(), &[])
            .await
            .expect("empty flag query")
            .is_empty()
    );
}
