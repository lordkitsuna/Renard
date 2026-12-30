//! Tests for the stored feed items: the upsert (with per-channel
//! trim), the video-id and latest-items reads, and the retention
//! delete (db tests require a test database).

use crate::DbError;
use crate::TestDb;
use crate::feed_store::FeedItemRow;
use crate::feed_store::recently_refreshed_channel_ids;

fn item(video_id: &str, uploaded_ms: i64) -> FeedItemRow {
    FeedItemRow {
        video_id: video_id.to_string(),
        uploaded_ms,
        payload: serde_json::json!({ "title": video_id }),
    }
}

#[tokio::test]
#[ignore = "requires test database"]
async fn feed_items_upsert_round_trip_and_nested_json() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let items = vec![
        FeedItemRow {
            video_id: "vid-b".to_string(),
            uploaded_ms: 2000,
            payload: serde_json::json!({
                "title": "B",
                "tags": ["a", "b"],
                "owner": { "name": "ch" }
            }),
        },
        FeedItemRow {
            video_id: "vid-a".to_string(),
            uploaded_ms: 1000,
            payload: serde_json::json!({ "title": "A" }),
        },
    ];

    let written = db
        .upsert_feed_items("ch-rt", &items)
        .await
        .expect("upsert succeeds");
    assert_eq!(written, 2, "both items are written");

    let ids = db
        .list_feed_video_ids("ch-rt")
        .await
        .expect("list succeeds");
    assert_eq!(
        ids,
        vec!["vid-a".to_string(), "vid-b".to_string()],
        "the ids are returned sorted"
    );

    let latest = db
        .latest_feed_items(&["ch-rt".to_string()], 10)
        .await
        .expect("latest succeeds");
    let stored_b = latest
        .iter()
        .find(|row| row.video_id == "vid-b")
        .expect("vid-b is stored");
    assert_eq!(
        stored_b.payload,
        serde_json::json!({
            "title": "B",
            "tags": ["a", "b"],
            "owner": { "name": "ch" }
        }),
        "the nested JSON payload survives the round trip"
    );
}

#[tokio::test]
#[ignore = "requires test database"]
async fn feed_items_upsert_updates_existing_row_and_keeps_one() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let first = vec![FeedItemRow {
        video_id: "vid-1".to_string(),
        uploaded_ms: 100,
        payload: serde_json::json!({ "title": "old" }),
    }];
    db.upsert_feed_items("ch-up", &first)
        .await
        .expect("first upsert succeeds");

    let second = vec![FeedItemRow {
        video_id: "vid-1".to_string(),
        uploaded_ms: 200,
        payload: serde_json::json!({ "title": "new" }),
    }];
    let written = db
        .upsert_feed_items("ch-up", &second)
        .await
        .expect("second upsert succeeds");
    assert_eq!(written, 1, "the upserted item is still written");

    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM feed_items \
         WHERE service = 'youtube' AND channel_id = 'ch-up' AND video_id = 'vid-1'",
    )
    .fetch_one(db.pool())
    .await
    .expect("count succeeds");
    assert_eq!(count, 1, "the video keeps one row");

    let latest = db
        .latest_feed_items(&["ch-up".to_string()], 10)
        .await
        .expect("latest succeeds");
    assert_eq!(latest.len(), 1, "one stored item");
    assert_eq!(latest[0].uploaded_ms, 200, "the upload time is replaced");
    assert_eq!(
        latest[0].payload,
        serde_json::json!({ "title": "new" }),
        "the payload is replaced"
    );
}

#[tokio::test]
#[ignore = "requires test database"]
async fn feed_items_upsert_empty_is_noop_and_over_200_is_invalid() {
    let test_db = TestDb::new().await;
    let db = test_db.db();

    let written = db
        .upsert_feed_items("ch-empty", &[])
        .await
        .expect("an empty upsert succeeds");
    assert_eq!(written, 0, "an empty list writes nothing");
    let ids = db
        .list_feed_video_ids("ch-empty")
        .await
        .expect("list succeeds");
    assert!(ids.is_empty(), "no rows were created");

    let items: Vec<FeedItemRow> = (1..=201)
        .map(|n| item(&format!("vid-{n}"), n as i64))
        .collect();
    let error = db
        .upsert_feed_items("ch-big", &items)
        .await
        .expect_err("over 200 items is rejected");
    assert!(
        matches!(error, DbError::InvalidInput(_)),
        "the rejection is an invalid-input error"
    );
}

#[tokio::test]
#[ignore = "requires test database"]
async fn feed_items_upsert_trims_channel_to_newest_50() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let first: Vec<FeedItemRow> = (1..=40)
        .map(|n| item(&format!("v-{n:02}"), n as i64))
        .collect();
    db.upsert_feed_items("ch-main", &first)
        .await
        .expect("first batch succeeds");
    let second: Vec<FeedItemRow> = (41..=60)
        .map(|n| item(&format!("v-{n:02}"), n as i64))
        .collect();
    let written = db
        .upsert_feed_items("ch-main", &second)
        .await
        .expect("second batch succeeds");
    assert_eq!(written, 20, "the second batch is written");

    let other: Vec<FeedItemRow> = (1..=3).map(|n| item(&format!("o-{n}"), n as i64)).collect();
    db.upsert_feed_items("ch-other", &other)
        .await
        .expect("the other channel is stored");

    let ids = db
        .list_feed_video_ids("ch-main")
        .await
        .expect("list succeeds");
    assert_eq!(ids.len(), 50, "the channel keeps its newest 50 items");
    for gone in 1..=10 {
        assert!(
            !ids.iter().any(|id| id == &format!("v-{gone:02}")),
            "the {gone}th oldest item is trimmed"
        );
    }
    assert!(
        ids.iter().any(|id| id == "v-11"),
        "the 11th oldest item survives"
    );
    let other_ids = db
        .list_feed_video_ids("ch-other")
        .await
        .expect("list succeeds");
    assert_eq!(other_ids.len(), 3, "the other channel is untouched");
}

#[tokio::test]
#[ignore = "requires test database"]
async fn feed_items_latest_orders_and_limits_per_channel() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let ch_a: Vec<FeedItemRow> = (10..=30)
        .step_by(10)
        .map(|n| item(&format!("a-{n}"), n as i64))
        .collect();
    let ch_b: Vec<FeedItemRow> = (5..=25)
        .step_by(20)
        .map(|n| item(&format!("b-{n}"), n as i64))
        .collect();
    let ch_c: Vec<FeedItemRow> = vec![item("c-40", 40)];
    db.upsert_feed_items("ch-a", &ch_a)
        .await
        .expect("ch-a succeeds");
    db.upsert_feed_items("ch-b", &ch_b)
        .await
        .expect("ch-b succeeds");
    db.upsert_feed_items("ch-c", &ch_c)
        .await
        .expect("ch-c succeeds");

    let ids = vec!["ch-a".to_string(), "ch-b".to_string(), "ch-c".to_string()];
    let latest = db
        .latest_feed_items(&ids, 2)
        .await
        .expect("latest succeeds");
    let expected: Vec<(&str, i64)> = vec![
        ("c-40", 40),
        ("a-30", 30),
        ("b-25", 25),
        ("a-20", 20),
        ("b-5", 5),
    ];
    assert_eq!(
        latest
            .iter()
            .map(|row| (row.video_id.as_str(), row.uploaded_ms))
            .collect::<Vec<_>>(),
        expected,
        "at most two per channel, newest first, ordered by uploaded_ms then channel then video"
    );

    let one = db
        .latest_feed_items(&ids, 0)
        .await
        .expect("per_channel 0 clamps to 1");
    assert_eq!(one.len(), 3, "one item per channel");
    let all = db
        .latest_feed_items(&ids, 1000)
        .await
        .expect("per_channel 1000 clamps to 100");
    assert_eq!(all.len(), 6, "all items fit under 100 per channel");
}

#[tokio::test]
#[ignore = "requires test database"]
async fn feed_items_newest_applies_one_limit_across_channels() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let ch_a: Vec<FeedItemRow> = (10..=30)
        .step_by(10)
        .map(|n| item(&format!("a-{n}"), n as i64))
        .collect();
    let ch_b: Vec<FeedItemRow> = vec![item("b-25", 25), item("b-5", 5)];
    db.upsert_feed_items("ch-a", &ch_a)
        .await
        .expect("ch-a succeeds");
    db.upsert_feed_items("ch-b", &ch_b)
        .await
        .expect("ch-b succeeds");
    db.upsert_feed_items("ch-other", &[item("o-99", 99)])
        .await
        .expect("ch-other succeeds");

    let ids = vec!["ch-a".to_string(), "ch-b".to_string()];
    let newest = db
        .newest_feed_items(&ids, 3)
        .await
        .expect("newest succeeds");
    assert_eq!(
        newest
            .iter()
            .map(|row| (row.video_id.as_str(), row.uploaded_ms))
            .collect::<Vec<_>>(),
        vec![("a-30", 30), ("b-25", 25), ("a-20", 20)],
        "the three newest rows of the asked channels, newest first"
    );
    let all = db
        .newest_feed_items(&ids, 1000)
        .await
        .expect("newest succeeds");
    assert_eq!(all.len(), 5, "every row of the asked channels fits");
    assert!(
        db.newest_feed_items(&[], 10)
            .await
            .expect("an empty id list succeeds")
            .is_empty(),
        "no ids read nothing"
    );
    let too_many: Vec<String> = (0..501).map(|n| format!("ch-{n}")).collect();
    assert!(
        matches!(
            db.newest_feed_items(&too_many, 10).await,
            Err(DbError::InvalidInput(_))
        ),
        "over 500 ids is rejected"
    );
}

#[tokio::test]
#[ignore = "requires test database"]
async fn feed_items_latest_empty_and_over_500_ids() {
    let test_db = TestDb::new().await;
    let db = test_db.db();

    let latest = db
        .latest_feed_items(&[], 10)
        .await
        .expect("an empty id list succeeds");
    assert!(latest.is_empty(), "no items are returned");

    let ids: Vec<String> = (0..501).map(|n| format!("ch-{n}")).collect();
    let error = db
        .latest_feed_items(&ids, 10)
        .await
        .expect_err("over 500 ids is rejected");
    assert!(
        matches!(error, DbError::InvalidInput(_)),
        "the rejection is an invalid-input error"
    );
}

#[tokio::test]
#[ignore = "requires test database"]
async fn feed_items_latest_ignores_other_channels_not_asked_for() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let ch_a: Vec<FeedItemRow> = (1..=3).map(|n| item(&format!("a-{n}"), n as i64)).collect();
    let ch_b: Vec<FeedItemRow> = (1..=3).map(|n| item(&format!("b-{n}"), n as i64)).collect();
    db.upsert_feed_items("ch-a", &ch_a)
        .await
        .expect("ch-a succeeds");
    db.upsert_feed_items("ch-b", &ch_b)
        .await
        .expect("ch-b succeeds");

    let latest = db
        .latest_feed_items(&["ch-a".to_string()], 10)
        .await
        .expect("latest succeeds");
    assert_eq!(
        latest
            .iter()
            .map(|row| row.channel_id.as_str())
            .collect::<Vec<_>>(),
        vec!["ch-a"; 3],
        "only the asked channel's items are returned"
    );
}

#[tokio::test]
#[ignore = "requires test database"]
async fn feed_items_delete_older_than_deletes_only_old_rows() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let items = vec![item("vid-old", 100), item("vid-new", 200)];
    db.upsert_feed_items("ch-del", &items)
        .await
        .expect("upsert succeeds");
    sqlx::query(
        "UPDATE feed_items \
         SET fetched_at = now() - interval '2 hours' \
         WHERE service = 'youtube' AND channel_id = 'ch-del' AND video_id = 'vid-old'",
    )
    .execute(db.pool())
    .await
    .expect("raw backdate succeeds");

    let deleted = db
        .delete_feed_items_older_than(3600)
        .await
        .expect("delete succeeds");
    assert_eq!(deleted, 1, "only the backdated row is deleted");
    let ids = db
        .list_feed_video_ids("ch-del")
        .await
        .expect("list succeeds");
    assert_eq!(ids, vec!["vid-new".to_string()], "the fresh row survives");

    let deleted_none = db
        .delete_feed_items_older_than(0)
        .await
        .expect("a non-positive age succeeds");
    assert_eq!(deleted_none, 0, "a non-positive age removes nothing");
}

#[tokio::test]
#[ignore = "requires test database"]
async fn feed_items_service_defaults_to_youtube_and_filters() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    sqlx::query(
        "INSERT INTO feed_items (service, channel_id, video_id, uploaded_ms, payload) \
         VALUES ('other', 'ch-svc', 'vid-1', 100, '{}'::jsonb)",
    )
    .execute(db.pool())
    .await
    .expect("raw insert succeeds");

    let service = sqlx::query_scalar::<_, String>(
        "SELECT service FROM feed_items \
         WHERE service = 'youtube' AND channel_id = 'ch-svc' AND video_id = 'vid-1'",
    )
    .fetch_optional(db.pool())
    .await
    .expect("select succeeds");
    assert_eq!(
        service, None,
        "the other-service row is not visible to the youtube functions"
    );

    db.upsert_feed_items("ch-svc", &[item("vid-yt", 50)])
        .await
        .expect("upsert succeeds");
    let service = sqlx::query_scalar::<_, String>(
        "SELECT service FROM feed_items \
         WHERE channel_id = 'ch-svc' AND video_id = 'vid-yt'",
    )
    .fetch_one(db.pool())
    .await
    .expect("select succeeds");
    assert_eq!(service, "youtube", "the upserted row defaults to youtube");

    let ids = db
        .list_feed_video_ids("ch-svc")
        .await
        .expect("list succeeds");
    assert_eq!(
        ids,
        vec!["vid-yt".to_string()],
        "the other-service row is not listed"
    );
    let latest = db
        .latest_feed_items(&["ch-svc".to_string()], 10)
        .await
        .expect("latest succeeds");
    assert!(
        latest.iter().all(|row| row.video_id != "vid-1"),
        "the other-service row is not counted"
    );

    let many: Vec<FeedItemRow> = (1..=55)
        .map(|n| item(&format!("v-{n:02}"), n as i64))
        .collect();
    db.upsert_feed_items("ch-svc", &many)
        .await
        .expect("the large upsert succeeds");
    let ids = db
        .list_feed_video_ids("ch-svc")
        .await
        .expect("list succeeds");
    assert_eq!(ids.len(), 50, "the youtube rows are trimmed to 50");
    let other_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM feed_items \
         WHERE service = 'other' AND channel_id = 'ch-svc'",
    )
    .fetch_one(db.pool())
    .await
    .expect("count succeeds");
    assert_eq!(other_count, 1, "the other-service row is not trimmed");
}

#[tokio::test]
#[ignore = "requires test database"]
async fn recently_refreshed_channel_ids_returns_only_recent() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let ids = vec![
        "ch-rec-a".to_string(),
        "ch-rec-b".to_string(),
        "ch-rec-c".to_string(),
        "ch-rec-d".to_string(),
    ];
    db.ensure_channel_feed_state(&ids)
        .await
        .expect("ensure state succeeds");
    db.finish_channel_refresh("ch-rec-a", true)
        .await
        .expect("refreshing A succeeds");
    sqlx::query(
        "UPDATE channel_feed_state \
         SET last_refresh_at = now() - interval '2 days' \
         WHERE service = 'youtube' AND channel_id = 'ch-rec-b'",
    )
    .execute(db.pool())
    .await
    .expect("raw backdate succeeds");
    sqlx::query(
        "DELETE FROM channel_feed_state \
         WHERE service = 'youtube' AND channel_id = 'ch-rec-d'",
    )
    .execute(db.pool())
    .await
    .expect("deleting D's state succeeds");

    let asked = vec![
        "ch-rec-a".to_string(),
        "ch-rec-b".to_string(),
        "ch-rec-c".to_string(),
        "ch-rec-d".to_string(),
        "ch-rec-never".to_string(),
    ];
    let fresh = recently_refreshed_channel_ids(db.pool(), &asked, 86400)
        .await
        .expect("the one-day query succeeds");
    assert_eq!(
        fresh,
        vec!["ch-rec-a".to_string()],
        "only the just-refreshed channel is recent"
    );

    let older = recently_refreshed_channel_ids(db.pool(), &asked, 3 * 86400)
        .await
        .expect("the three-day query succeeds");
    assert_eq!(
        older,
        vec!["ch-rec-a".to_string(), "ch-rec-b".to_string()],
        "the two-day-old refresh counts at a three-day window, sorted"
    );
}

#[tokio::test]
#[ignore = "requires test database"]
async fn recently_refreshed_channel_ids_edge_cases() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let pool = db.pool();

    let none = recently_refreshed_channel_ids(pool, &[], 86400)
        .await
        .expect("the empty query succeeds");
    assert!(none.is_empty(), "empty input returns no ids");

    let too_many: Vec<String> = (0..501).map(|i| format!("ch-rec-many-{i}")).collect();
    let result = recently_refreshed_channel_ids(pool, &too_many, 86400).await;
    assert!(
        matches!(result, Err(DbError::InvalidInput(_))),
        "over 500 ids is rejected"
    );

    let zero = recently_refreshed_channel_ids(pool, &["ch-rec-a".to_string()], 0)
        .await
        .expect("the zero-age query succeeds");
    assert!(zero.is_empty(), "zero age returns no ids");

    let negative = recently_refreshed_channel_ids(pool, &["ch-rec-a".to_string()], -1)
        .await
        .expect("the negative-age query succeeds");
    assert!(negative.is_empty(), "negative age returns no ids");

    sqlx::query(
        "INSERT INTO channel_feed_state \
            (service, channel_id, next_refresh_at, interval_secs, last_refresh_at) \
         VALUES ('other', 'ch-rec-other', now(), 1800, now())",
    )
    .execute(pool)
    .await
    .expect("raw insert succeeds");
    let other = recently_refreshed_channel_ids(pool, &["ch-rec-other".to_string()], 86400)
        .await
        .expect("the other-service query succeeds");
    assert!(other.is_empty(), "non-youtube state is never returned");
}
