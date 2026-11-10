//! Tests for the durable metadata cache (require a test database).

use serde_json::json;

use crate::TestDb;

#[tokio::test]
#[ignore = "requires test database"]
async fn metadata_cache_put_get_round_trip() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let payload = json!({
        "title": "A title",
        "stats": { "views": 42, "tags": ["one", "two"] }
    });

    db.put_cached_metadata("stream", "vid-1", &payload)
        .await
        .expect("put succeeds");

    let cached = db
        .get_cached_metadata("stream", "vid-1")
        .await
        .expect("get succeeds")
        .expect("the row is cached");
    assert_eq!(cached.payload, payload, "the nested payload survives");
    assert!(cached.age_secs >= 0, "the age is non-negative");
    assert!(cached.age_secs < 60, "the age is small right after the put");
}

#[tokio::test]
#[ignore = "requires test database"]
async fn metadata_cache_put_overwrites_and_refreshes_fetched_at() {
    let test_db = TestDb::new().await;
    let db = test_db.db();

    db.put_cached_metadata("channel", "ch-1", &json!({"n": 1}))
        .await
        .expect("first put succeeds");
    db.put_cached_metadata("channel", "ch-1", &json!({"n": 2}))
        .await
        .expect("second put succeeds");

    let cached = db
        .get_cached_metadata("channel", "ch-1")
        .await
        .expect("get succeeds")
        .expect("the row is cached");
    assert_eq!(cached.payload, json!({"n": 2}), "the second payload wins");
    assert!(cached.age_secs >= 0, "the age is non-negative");
    assert!(cached.age_secs < 60, "the put refreshed the timestamp");

    let rows = sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM metadata_cache WHERE kind = 'channel' AND cache_key = 'ch-1'",
    )
    .fetch_one(db.pool())
    .await
    .expect("count succeeds");
    assert_eq!(rows, 1, "the key still holds exactly one row");
}

#[tokio::test]
#[ignore = "requires test database"]
async fn metadata_cache_absent_key_is_none() {
    let test_db = TestDb::new().await;
    let db = test_db.db();

    let cached = db
        .get_cached_metadata("playlist", "absent")
        .await
        .expect("get succeeds");
    assert_eq!(cached, None, "no payload was stored");
}

#[tokio::test]
#[ignore = "requires test database"]
async fn metadata_cache_kinds_are_isolated() {
    let test_db = TestDb::new().await;
    let db = test_db.db();

    db.put_cached_metadata("stream", "same-key", &json!({"kind": "stream"}))
        .await
        .expect("first put succeeds");
    db.put_cached_metadata("playlist", "same-key", &json!({"kind": "playlist"}))
        .await
        .expect("second put succeeds");

    let stream = db
        .get_cached_metadata("stream", "same-key")
        .await
        .expect("get succeeds")
        .expect("the stream row is cached");
    let playlist = db
        .get_cached_metadata("playlist", "same-key")
        .await
        .expect("get succeeds")
        .expect("the playlist row is cached");
    assert_eq!(
        stream.payload,
        json!({"kind": "stream"}),
        "the stream payload survives"
    );
    assert_eq!(
        playlist.payload,
        json!({"kind": "playlist"}),
        "the playlist payload survives"
    );

    let rows = sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM metadata_cache WHERE cache_key = 'same-key'",
    )
    .fetch_one(db.pool())
    .await
    .expect("count succeeds");
    assert_eq!(rows, 2, "the two kinds hold two rows");
}

#[tokio::test]
#[ignore = "requires test database"]
async fn metadata_cache_delete_reports_presence() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    db.put_cached_metadata("channel_by_name", "SomeName", &json!({}))
        .await
        .expect("put succeeds");

    let deleted = db
        .delete_cached_metadata("channel_by_name", "SomeName")
        .await
        .expect("delete succeeds");
    assert!(deleted, "the delete found the row");

    let deleted_again = db
        .delete_cached_metadata("channel_by_name", "SomeName")
        .await
        .expect("second delete succeeds");
    assert!(!deleted_again, "the row is already gone");
}

#[tokio::test]
#[ignore = "requires test database"]
async fn metadata_cache_service_defaults_to_youtube() {
    let test_db = TestDb::new().await;
    let db = test_db.db();

    sqlx::query(
        "INSERT INTO metadata_cache (kind, cache_key, payload) \
         VALUES ('stream', 'vid-2', '{}'::jsonb)",
    )
    .execute(db.pool())
    .await
    .expect("raw insert succeeds");

    let service = sqlx::query_scalar::<_, String>("SELECT service FROM metadata_cache")
        .fetch_one(db.pool())
        .await
        .expect("select succeeds");
    assert_eq!(service, "youtube", "the service defaults to youtube");
}

#[tokio::test]
#[ignore = "requires test database"]
async fn metadata_cache_older_than_deletes_only_old_rows() {
    let test_db = TestDb::new().await;
    let db = test_db.db();

    db.put_cached_metadata("stream", "new", &json!({}))
        .await
        .expect("first put succeeds");
    db.put_cached_metadata("stream", "old", &json!({}))
        .await
        .expect("second put succeeds");

    sqlx::query(
        "UPDATE metadata_cache SET fetched_at = now() - interval '2 hours' WHERE cache_key = 'old'",
    )
    .execute(db.pool())
    .await
    .expect("backdate succeeds");

    let deleted = db
        .delete_cached_metadata_older_than(3600)
        .await
        .expect("delete succeeds");
    assert_eq!(deleted, 1, "only the backdated row is removed");

    let remaining = sqlx::query_scalar::<_, String>(
        "SELECT cache_key FROM metadata_cache WHERE kind = 'stream'",
    )
    .fetch_one(db.pool())
    .await
    .expect("select succeeds");
    assert_eq!(remaining, "new", "the fresh row survives");

    let deleted_none = db
        .delete_cached_metadata_older_than(0)
        .await
        .expect("non-positive delete succeeds");
    assert_eq!(deleted_none, 0, "a non-positive age deletes nothing");
    let deleted_negative = db
        .delete_cached_metadata_older_than(-5)
        .await
        .expect("negative delete succeeds");
    assert_eq!(deleted_negative, 0, "a negative age deletes nothing");

    let rows = sqlx::query_scalar::<_, i64>("SELECT count(*) FROM metadata_cache")
        .fetch_one(db.pool())
        .await
        .expect("count succeeds");
    assert_eq!(rows, 1, "the remaining row was not deleted");
}
