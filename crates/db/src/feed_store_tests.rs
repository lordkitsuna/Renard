//! Tests for the feed store: pure interval math, plus the channel
//! refresh-state db functions (db tests require a test database).

use crate::TestDb;
use crate::feed_store::next_interval_secs;

#[test]
fn next_interval_halves_on_new_video_with_floor() {
    assert_eq!(
        next_interval_secs(1800, true),
        900,
        "a new video halves the interval"
    );
    assert_eq!(next_interval_secs(900, true), 900, "the floor holds at 900");
    assert_eq!(
        next_interval_secs(1000, true),
        900,
        "the floor holds below 1800"
    );
}

#[test]
fn next_interval_grows_by_half_without_new_video_with_cap() {
    assert_eq!(
        next_interval_secs(1800, false),
        2700,
        "no new video grows by half"
    );
    assert_eq!(
        next_interval_secs(20000, false),
        21600,
        "the cap holds at 21600"
    );
    assert_eq!(
        next_interval_secs(21600, false),
        21600,
        "the cap holds at 21600"
    );
}

#[test]
fn next_interval_clamps_out_of_range_input() {
    let currents = [0, -5, i64::MAX];
    for current in currents {
        for found_new in [true, false] {
            let next = next_interval_secs(current, found_new);
            assert!(
                (900..=21600).contains(&next),
                "current {current}, found_new {found_new} -> {next} escapes the range"
            );
        }
    }
}

#[tokio::test]
#[ignore = "requires test database"]
async fn feed_state_list_subscribed_ids_is_distinct_and_limited() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let alice = db
        .create_user("alice", "hash", true)
        .await
        .expect("create alice");
    let bob = db
        .create_user("bob", "hash", true)
        .await
        .expect("create bob");
    db.subscribe(alice.id, "youtube", "ch-a")
        .await
        .expect("alice subscribes to ch-a");
    db.subscribe(alice.id, "youtube", "ch-b")
        .await
        .expect("alice subscribes to ch-b");
    db.subscribe(bob.id, "youtube", "ch-a")
        .await
        .expect("bob subscribes to ch-a");

    let ids = db
        .list_subscribed_channel_ids(10)
        .await
        .expect("list succeeds");
    assert_eq!(
        ids,
        vec!["ch-a".to_string(), "ch-b".to_string()],
        "the ids are distinct and sorted"
    );

    assert_eq!(
        db.list_subscribed_channel_ids(1)
            .await
            .expect("list succeeds")
            .len(),
        1,
        "the limit is respected"
    );
}

#[tokio::test]
#[ignore = "requires test database"]
async fn feed_state_ensure_inserts_missing_only_and_spreads_first_refresh() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let ids = vec!["ch-a".to_string(), "ch-b".to_string(), "ch-c".to_string()];

    assert_eq!(
        db.ensure_channel_feed_state(&ids)
            .await
            .expect("ensure succeeds"),
        3,
        "the first call inserts every id"
    );
    assert_eq!(
        db.ensure_channel_feed_state(&ids)
            .await
            .expect("ensure succeeds"),
        0,
        "the second call inserts nothing"
    );

    let within = sqlx::query_scalar::<_, bool>(
        "SELECT next_refresh_at >= now() - interval '5 seconds' \
         AND next_refresh_at <= now() + interval '1800 seconds' \
         FROM channel_feed_state WHERE service = 'youtube'",
    )
    .fetch_all(&db.pool)
    .await
    .expect("check succeeds");
    assert!(
        within.iter().all(|ok| *ok),
        "every first refresh falls within the initial interval"
    );
}

#[tokio::test]
#[ignore = "requires test database"]
async fn feed_state_ensure_rejects_more_than_5000_ids() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let ids: Vec<String> = (1..=5001).map(|n| format!("ch-{n}")).collect();

    let result = db.ensure_channel_feed_state(&ids).await;
    match &result {
        Err(crate::DbError::InvalidInput(message)) => {
            assert_eq!(*message, "too many channel ids");
        }
        other => panic!("expected InvalidInput, got {other:?}"),
    }
}

#[tokio::test]
#[ignore = "requires test database"]
async fn feed_state_claim_due_returns_only_due_and_leases_them() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    sqlx::query(
        "INSERT INTO channel_feed_state \
         (service, channel_id, next_refresh_at, interval_secs) \
         VALUES ('youtube', 'ch-due', now() - interval '1 minute', 1800), \
                ('youtube', 'ch-future', now() + interval '1 hour', 1800)",
    )
    .execute(&db.pool)
    .await
    .expect("seed succeeds");

    let claimed = db.claim_due_channels(10).await.expect("claim succeeds");
    assert_eq!(
        claimed,
        vec![crate::feed_store::DueChannel {
            channel_id: "ch-due".to_string(),
            interval_secs: 1800,
        }],
        "only the due channel is claimed"
    );

    assert!(
        db.claim_due_channels(10)
            .await
            .expect("claim succeeds")
            .is_empty(),
        "the leased channel is not due again right away"
    );

    let leased = sqlx::query_scalar::<_, bool>(
        "SELECT next_refresh_at >= now() + interval '14 minutes' \
         AND next_refresh_at <= now() + interval '16 minutes' \
         FROM channel_feed_state WHERE channel_id = 'ch-due'",
    )
    .fetch_one(&db.pool)
    .await
    .expect("lease check succeeds");
    assert!(leased, "the lease moves the claim about 15 minutes ahead");
}

#[tokio::test]
#[ignore = "requires test database"]
async fn feed_state_claim_respects_limit_and_clamps() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    sqlx::query(
        "INSERT INTO channel_feed_state \
         (service, channel_id, next_refresh_at, interval_secs) \
         VALUES ('youtube', 'ch-a', now() - interval '1 minute', 1800), \
                ('youtube', 'ch-b', now() - interval '1 minute', 1800), \
                ('youtube', 'ch-c', now() - interval '1 minute', 1800)",
    )
    .execute(&db.pool)
    .await
    .expect("seed succeeds");

    assert_eq!(
        db.claim_due_channels(2)
            .await
            .expect("claim succeeds")
            .len(),
        2,
        "the limit is respected"
    );

    sqlx::query(
        "UPDATE channel_feed_state \
         SET next_refresh_at = now() - interval '1 minute' \
         WHERE service = 'youtube'",
    )
    .execute(&db.pool)
    .await
    .expect("re-due succeeds");
    assert_eq!(
        db.claim_due_channels(0)
            .await
            .expect("claim succeeds")
            .len(),
        1,
        "limit 0 is clamped to 1"
    );
}

#[tokio::test]
#[ignore = "requires test database"]
async fn feed_state_finish_matches_rust_interval_rule_and_sets_jittered_next() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let cases: [(i64, bool); 6] = [
        (1800, true),
        (1800, false),
        (900, true),
        (900, false),
        (21600, true),
        (21600, false),
    ];
    for (interval, found_new) in cases {
        let channel_id = format!("ch-{interval}-{found_new}");
        sqlx::query(
            "INSERT INTO channel_feed_state \
             (service, channel_id, next_refresh_at, interval_secs) \
             VALUES ('youtube', $1, now(), $2)",
        )
        .bind(&channel_id)
        .bind(interval)
        .execute(&db.pool)
        .await
        .expect("seed succeeds");

        assert!(
            db.finish_channel_refresh(&channel_id, found_new)
                .await
                .expect("finish succeeds"),
            "the refresh lands on the row"
        );

        let row: (i64, bool, bool, bool) = sqlx::query_as(
            "SELECT interval_secs, \
                    next_refresh_at >= now() + make_interval(secs => interval_secs) \
                        - interval '5 seconds', \
                    next_refresh_at <= now() \
                        + make_interval(secs => interval_secs * 1.2 + 10), \
                    last_new_video_at IS NOT NULL \
             FROM channel_feed_state WHERE service = 'youtube' AND channel_id = $1",
        )
        .bind(&channel_id)
        .fetch_one(&db.pool)
        .await
        .expect("check succeeds");
        assert_eq!(
            row.0,
            next_interval_secs(interval, found_new),
            "the SQL interval rule matches the Rust rule"
        );
        assert!(row.1, "the next refresh is at least one new interval away");
        assert!(row.2, "the next refresh is within 20% jitter");
        assert_eq!(
            row.3, found_new,
            "last_new_video_at is set only when a new video was found"
        );
    }
}

#[tokio::test]
#[ignore = "requires test database"]
async fn feed_state_finish_absent_channel_returns_false() {
    let test_db = TestDb::new().await;
    let db = test_db.db();

    assert!(
        !db.finish_channel_refresh("ch-missing", true)
            .await
            .expect("finish succeeds"),
        "no row means no update"
    );
}

#[tokio::test]
#[ignore = "requires test database"]
async fn feed_state_delete_unsubscribed_removes_only_orphans() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let alice = db
        .create_user("alice", "hash", true)
        .await
        .expect("create alice");
    let bob = db
        .create_user("bob", "hash", true)
        .await
        .expect("create bob");
    db.subscribe(alice.id, "youtube", "ch-a")
        .await
        .expect("alice subscribes to ch-a");
    db.subscribe(alice.id, "youtube", "ch-b")
        .await
        .expect("alice subscribes to ch-b");
    db.subscribe(bob.id, "youtube", "ch-a")
        .await
        .expect("bob subscribes to ch-a");
    let ids = vec!["ch-a".to_string(), "ch-b".to_string()];
    assert_eq!(
        db.ensure_channel_feed_state(&ids)
            .await
            .expect("ensure succeeds"),
        2,
        "both channels get a state row"
    );

    db.unsubscribe(alice.id, "youtube", "ch-b")
        .await
        .expect("alice unsubscribes from ch-b");

    assert_eq!(
        db.delete_unsubscribed_feed_state()
            .await
            .expect("delete succeeds"),
        1,
        "only the orphan row is removed"
    );
    let remaining: Vec<String> =
        sqlx::query_scalar("SELECT channel_id FROM channel_feed_state WHERE service = 'youtube'")
            .fetch_all(&db.pool)
            .await
            .expect("check succeeds");
    assert_eq!(
        remaining,
        vec!["ch-a".to_string()],
        "the kept channel survives"
    );
}

#[tokio::test]
#[ignore = "requires test database"]
async fn feed_tables_service_defaults_to_youtube() {
    let test_db = TestDb::new().await;
    let db = test_db.db();

    sqlx::query("INSERT INTO channel_feed_state (channel_id) VALUES ('ch-x')")
        .execute(&db.pool)
        .await
        .expect("state insert succeeds");
    sqlx::query(
        "INSERT INTO feed_items (channel_id, video_id, payload) \
                 VALUES ('ch-x', 'vid-1', $1::jsonb)",
    )
    .bind(serde_json::json!({"title": "x"}))
    .execute(&db.pool)
    .await
    .expect("item insert succeeds");

    let state_service: String =
        sqlx::query_scalar("SELECT service FROM channel_feed_state WHERE channel_id = 'ch-x'")
            .fetch_one(&db.pool)
            .await
            .expect("state check succeeds");
    assert_eq!(
        state_service, "youtube",
        "the state row defaults to youtube"
    );
    let item_service: String =
        sqlx::query_scalar("SELECT service FROM feed_items WHERE video_id = 'vid-1'")
            .fetch_one(&db.pool)
            .await
            .expect("item check succeeds");
    assert_eq!(item_service, "youtube", "the item row defaults to youtube");
}

/// Seeds one feed-state row with the given interval and gone count.
async fn seed_state(db: &crate::Db, channel_id: &str, interval_secs: i64, gone_count: i64) {
    sqlx::query(
        "INSERT INTO channel_feed_state \
         (service, channel_id, next_refresh_at, interval_secs, gone_count) \
         VALUES ('youtube', $1, now(), $2, $3)",
    )
    .bind(channel_id)
    .bind(interval_secs)
    .bind(gone_count)
    .execute(&db.pool)
    .await
    .expect("seed succeeds");
}

/// The (gone count, gone-since set, interval, next refresh in the future).
async fn gone_state(db: &crate::Db, channel_id: &str) -> (i32, bool, i64, bool) {
    sqlx::query_as::<_, (i32, bool, i64, bool)>(
        "SELECT gone_count, gone_since IS NOT NULL, interval_secs, next_refresh_at > now() \
         FROM channel_feed_state \
         WHERE service = 'youtube' AND channel_id = $1",
    )
    .bind(channel_id)
    .fetch_one(&db.pool)
    .await
    .expect("the state row reads")
}

#[tokio::test]
#[ignore = "requires test database"]
async fn feed_state_record_gone_below_threshold_keeps_interval() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    seed_state(db, "ch-gone", 1800, 0).await;

    for round in 1..=2 {
        assert!(
            db.record_gone_channel("ch-gone")
                .await
                .expect("the record succeeds")
        );
        let (count, since, interval, future) = gone_state(db, "ch-gone").await;
        assert_eq!(count, round, "the gone count increments");
        assert!(since, "the first gone time is stamped");
        assert_eq!(interval, 1800, "below the threshold the interval holds");
        assert!(future, "the next refresh is scheduled in the future");
    }
}

#[tokio::test]
#[ignore = "requires test database"]
async fn feed_state_record_gone_at_threshold_holds_24_hours() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    seed_state(db, "ch-gone", 1800, 2).await;

    assert!(
        db.record_gone_channel("ch-gone")
            .await
            .expect("the record succeeds")
    );
    let (count, since, interval, future) = gone_state(db, "ch-gone").await;
    assert_eq!(count, 3, "the gone count reaches the threshold");
    assert!(since, "the gone time stays set");
    assert_eq!(
        interval, 86400,
        "at the threshold the interval jumps to 24 h"
    );
    assert!(future, "the next refresh is in the future");
    let far: bool = sqlx::query_scalar(
        "SELECT next_refresh_at >= now() + interval '86400 seconds' \
         FROM channel_feed_state WHERE service = 'youtube' AND channel_id = 'ch-gone'",
    )
    .fetch_one(&db.pool)
    .await
    .expect("the far check succeeds");
    assert!(far, "the next refresh is at least 24 h away");
}

#[tokio::test]
#[ignore = "requires test database"]
async fn feed_state_finish_resets_the_gone_state() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    seed_state(db, "ch-gone", 86400, 3).await;

    assert!(
        db.finish_channel_refresh("ch-gone", true)
            .await
            .expect("the finish succeeds")
    );
    let (count, since, interval, future) = gone_state(db, "ch-gone").await;
    assert_eq!(count, 0, "the gone count resets");
    assert!(!since, "the gone time clears");
    assert_eq!(interval, 43200, "a found video halves the gone interval");
    assert!(future, "the next refresh is scheduled in the future");
}

#[tokio::test]
#[ignore = "requires test database"]
async fn feed_state_gone_channel_ids_filters_by_threshold() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    seed_state(db, "ch-gone", 86400, 3).await;
    seed_state(db, "ch-alive", 1800, 2).await;

    let gone = db
        .gone_channel_ids(&["ch-alive".to_string(), "ch-gone".to_string()])
        .await
        .expect("the gone ids read");
    assert_eq!(
        gone,
        vec!["ch-gone".to_string()],
        "only the threshold channel is gone"
    );
    assert!(
        db.gone_channel_ids(&[])
            .await
            .expect("the empty read succeeds")
            .is_empty(),
        "no ids, no query, no rows"
    );
}
