//! Ignored test: the Postgres metadata cache round-trips a payload.

use serde_json::json;

#[tokio::test]
#[ignore = "requires test database"]
async fn db_persistent_cache_round_trip() {
    let test_db = db::TestDb::new().await;
    let db = test_db.db();

    let payload = json!({"kind": "round-trip"});
    db.put_cached_metadata("stream", "dQw4w9WgXcQ", &payload)
        .await
        .expect("put succeeds");

    let entry = db
        .get_cached_metadata("stream", "dQw4w9WgXcQ")
        .await
        .expect("get succeeds")
        .expect("row exists");
    assert_eq!(entry.payload, payload);
    assert!((0..=10).contains(&entry.age_secs));

    let missing = db
        .get_cached_metadata("stream", "missing-key")
        .await
        .expect("get succeeds");
    assert!(missing.is_none());
}
