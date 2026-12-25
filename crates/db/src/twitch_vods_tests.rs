//! Database tests for the backfilled Twitch broadcasts (twitch-feed-1).
//! They need the test database, so every test is `#[ignore]`.

use std::collections::HashMap;

use uuid::Uuid;

use crate::{Db, TestDb, TwitchLiveStatus, TwitchVodRow, twitch_apply_round};

/// A Twitch channel id; only its shape matters here.
const CH: &str = "100000001";

fn vod(id: &str, uploaded_ms: i64) -> TwitchVodRow {
    TwitchVodRow {
        vod_id: id.to_owned(),
        uploaded_ms,
        payload: serde_json::json!({ "type": "stream", "title": format!("VOD {id}"), "vodId": id }),
    }
}

async fn followed(db: &Db) -> Uuid {
    let user = db
        .create_user("vodfan", "hash", false)
        .await
        .expect("the user is created")
        .id;
    db.subscribe_twitch(user, CH, "Chan", "chan")
        .await
        .expect("the follow is stored");
    user
}

/// The channel's Twitch feed item ids, newest first.
async fn item_ids(db: &Db) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT video_id FROM feed_items WHERE service = 'twitch' AND channel_id = $1 \
         ORDER BY uploaded_ms DESC, video_id",
    )
    .bind(CH)
    .fetch_all(db.pool())
    .await
    .expect("the items are read")
}

async fn apply_round(db: &Db, statuses: &[TwitchLiveStatus]) {
    let logins: HashMap<String, String> = HashMap::from([(CH.to_owned(), "chan".to_owned())]);
    let mut tx = db.pool().begin().await.expect("transaction begins");
    twitch_apply_round(&mut tx, statuses, &logins, 10_000_000)
        .await
        .expect("round applies");
    tx.commit().await.expect("round commits");
}

fn live_with_vod(started_ms: i64, vod_id: Option<&str>) -> TwitchLiveStatus {
    TwitchLiveStatus {
        channel_id: CH.to_owned(),
        live: true,
        title: Some("Live".to_owned()),
        viewers: Some(5),
        started_ms: Some(started_ms),
        vod_id: vod_id.map(str::to_owned),
        ..Default::default()
    }
}

#[tokio::test]
#[ignore = "requires test database"]
async fn backfilled_vods_are_stored_updated_and_trimmed() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    followed(db).await;

    let written = db
        .store_twitch_vods(CH, &[vod("11", 1_000), vod("12", 2_000)])
        .await
        .expect("the VODs are stored");
    assert_eq!(written, 2);
    assert_eq!(item_ids(db).await, vec!["vod-12", "vod-11"]);

    // Stored again with a new field: one row, the payload merged.
    let mut again = vod("12", 2_000);
    again.payload["views"] = serde_json::json!(40);
    db.store_twitch_vods(CH, &[again])
        .await
        .expect("the VOD is updated");
    let payload: serde_json::Value = sqlx::query_scalar(
        "SELECT payload FROM feed_items WHERE service = 'twitch' AND video_id = 'vod-12'",
    )
    .fetch_one(db.pool())
    .await
    .expect("the row is read");
    assert_eq!(payload["views"], 40);
    assert_eq!(payload["title"], "VOD 12", "earlier fields stay");

    // More than a page: only the newest rows stay.
    let many: Vec<TwitchVodRow> = (0..40)
        .map(|n| vod(&format!("{}", 100 + n), 10_000 + n))
        .collect();
    db.store_twitch_vods(CH, &many)
        .await
        .expect("the VODs are stored");
    let ids = item_ids(db).await;
    assert_eq!(ids.len(), 30, "trimmed to one page");
    assert_eq!(ids[0], "vod-139", "the newest stays");

    test_db.drop_schema().await;
}

/// A VOD the poller's own broadcast item names, or the archive of the
/// stream live now, is not stored twice; and the poller drops a backfilled
/// copy once it learns the VOD id.
#[tokio::test]
#[ignore = "requires test database"]
async fn the_pollers_own_broadcast_item_wins() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    followed(db).await;

    // A stream live now whose archive is VOD 21: the backfill skips it.
    apply_round(db, &[live_with_vod(5_000, Some("21"))]).await;
    db.store_twitch_vods(CH, &[vod("21", 5_100)])
        .await
        .expect("the store runs");
    assert_eq!(item_ids(db).await, vec!["live-5000"]);

    // After the stream ended the poller's item still names it: skipped.
    apply_round(
        db,
        &[TwitchLiveStatus {
            channel_id: CH.to_owned(),
            live: false,
            ..Default::default()
        }],
    )
    .await;
    db.store_twitch_vods(CH, &[vod("21", 5_100)])
        .await
        .expect("the store runs");
    assert_eq!(item_ids(db).await, vec!["live-5000"]);

    // A broadcast backfilled first (it began before the follow) and then
    // seen live by the poller: the backfilled row goes.
    db.store_twitch_vods(CH, &[vod("31", 8_000)])
        .await
        .expect("the VOD is stored");
    assert_eq!(item_ids(db).await, vec!["vod-31", "live-5000"]);
    apply_round(db, &[live_with_vod(8_000, Some("31"))]).await;
    assert_eq!(item_ids(db).await, vec!["live-8000", "live-5000"]);

    test_db.drop_schema().await;
}
