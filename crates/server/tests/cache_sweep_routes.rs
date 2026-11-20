//! Ignored tests: the periodic metadata cache and expired session cleanup
//! sweep.

use std::time::Duration;

/// Backdates the row with `cache_key` by `hours` hours via a raw UPDATE,
/// because `put_cached_metadata` always stores `fetched_at = now()`.
async fn backdate_hours(db: &db::Db, cache_key: &str, hours: i64) {
    let sql = format!(
        "UPDATE metadata_cache SET fetched_at = fetched_at - INTERVAL '{hours} hours' \
         WHERE cache_key = '{cache_key}'"
    );
    sqlx::query(sqlx::AssertSqlSafe(sql))
        .execute(db.pool())
        .await
        .expect("backdating the cache row succeeds");
}

#[tokio::test]
#[ignore = "requires test database"]
async fn cache_sweep_once_deletes_only_rows_older_than_max_age() {
    let test_db = db::TestDb::new().await;
    let db = test_db.db();
    db.put_cached_metadata("stream", "old_key", &serde_json::json!({"v": 1}))
        .await
        .unwrap();
    db.put_cached_metadata("stream", "fresh_key", &serde_json::json!({"v": 2}))
        .await
        .unwrap();
    backdate_hours(db, "old_key", 24).await;
    assert_eq!(
        server::cache_sweep::sweep_once(db, 3600).await,
        1,
        "only the 24 h old row is older than 3600 s"
    );
    assert!(
        db.get_cached_metadata("stream", "fresh_key")
            .await
            .unwrap()
            .is_some(),
        "fresh row must survive the sweep"
    );
}

#[tokio::test]
#[ignore = "requires test database"]
async fn cache_sweep_once_on_empty_table_returns_zero() {
    let test_db = db::TestDb::new().await;
    let db = test_db.db();
    assert_eq!(server::cache_sweep::sweep_once(db, 3600).await, 0);
}

#[tokio::test]
#[ignore = "requires test database"]
async fn sweep_once_also_deletes_expired_sessions() {
    let test_db = db::TestDb::new().await;
    let db = test_db.db();
    let user = db
        .create_user("alice", "hash", false)
        .await
        .expect("create succeeds");
    db.create_session(user.id, b"hash-expired", -1)
        .await
        .expect("expired session created");
    db.create_session(user.id, b"hash-live", 3600)
        .await
        .expect("live session created");

    let removed = server::cache_sweep::sweep_once(db, 3600).await;
    assert_eq!(removed, 0, "no metadata rows are affected");
    assert!(
        db.session_user(b"hash-expired")
            .await
            .expect("lookup succeeds")
            .is_none(),
        "the expired session is deleted by the sweep"
    );
    assert!(
        db.session_user(b"hash-live")
            .await
            .expect("lookup succeeds")
            .is_some(),
        "the live session survives the sweep"
    );
}

#[tokio::test]
#[ignore = "requires test database"]
async fn cache_sweep_loop_runs_immediately_at_start() {
    let test_db = db::TestDb::new().await;
    let db = test_db.db();
    db.put_cached_metadata("stream", "eight_days", &serde_json::json!({"v": 1}))
        .await
        .unwrap();
    backdate_hours(db, "eight_days", 8 * 24).await;
    server::cache_sweep::spawn_cache_sweep(db.clone());
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    while db
        .get_cached_metadata("stream", "eight_days")
        .await
        .unwrap()
        .is_some()
    {
        assert!(
            std::time::Instant::now() < deadline,
            "row not deleted within 3 s of spawning the sweep"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}
