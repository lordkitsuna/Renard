//! Integration tests for the watch-history routes: /x/history, /x/history/settings
//! and /x/history/{videoId}.
//!
//! The routes without a database need no network; the account routes need the
//! test database and are marked ignored.

mod common;

use axum::Router;
use axum::http::StatusCode;
use common::accounts::{
    INVALID_SESSION, NOT_ENABLED, app, delete, get_json, post, put, register, registration_app,
};
use db::TestDb;
use serde_json::{Value, json};
use server::server_config::ServerConfig;

const VIDEO_A: &str = "aBcDeFgHiJk";
const VIDEO_B: &str = "kLmNoPqRsTu";
const VIDEO_C: &str = "vWxYzAbCdEf";

/// Posts a watch record for `video_id` at `position` seconds.
async fn record(router: Router, token: &str, video_id: &str, position: i64) -> (StatusCode, Value) {
    let body = json!({"videoId": video_id, "position": position, "duration": 600}).to_string();
    post(router, "/x/history", &body, Some(token)).await
}

/// The item whose stream url points at `video_id`, or None.
fn item_for(value: &Value, video_id: &str) -> Option<Value> {
    let items = value["items"]
        .as_array()
        .expect("an items array is returned");
    let url = format!("/watch?v={video_id}");
    items
        .iter()
        .find(|item| item["url"].as_str() == Some(&url))
        .cloned()
}

#[tokio::test]
async fn history_routes_are_disabled_without_database() {
    let (status, value) = post(
        app(&ServerConfig::default(), None),
        "/x/history",
        r#"{"videoId": "aBcDeFgHiJk", "position": 0}"#,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "POST /x/history is 404");
    assert_eq!(value["error"], NOT_ENABLED, "POST /x/history");

    let (status, value) = get_json(app(&ServerConfig::default(), None), "/x/history", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "GET /x/history is 404");
    assert_eq!(value["error"], NOT_ENABLED, "GET /x/history");

    let (status, _value) = delete(app(&ServerConfig::default(), None), "/x/history", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "DELETE /x/history is 404");

    let (status, _value) = delete(
        app(&ServerConfig::default(), None),
        &format!("/x/history/{VIDEO_A}"),
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "DELETE /x/history/<videoId> is 404"
    );

    let (status, value) = get_json(
        app(&ServerConfig::default(), None),
        "/x/history/settings",
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "GET /x/history/settings is 404"
    );
    assert_eq!(value["error"], NOT_ENABLED, "GET /x/history/settings");

    let (status, _value) = put(
        app(&ServerConfig::default(), None),
        "/x/history/settings",
        r#"{"enabled": false}"#,
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "PUT /x/history/settings is 404"
    );
}

#[tokio::test]
#[ignore = "requires test database"]
async fn history_record_list_and_paging() {
    let test_db = TestDb::new().await;
    let router = registration_app(&test_db);
    let token = register(router.clone(), "alice").await;

    let (status, value) = record(router.clone(), &token, VIDEO_A, 42).await;
    assert_eq!(status, StatusCode::OK, "recording succeeds");
    assert_eq!(value["message"], "ok", "recording is acknowledged");
    let (status, _value) = record(router.clone(), &token, VIDEO_B, 10).await;
    assert_eq!(status, StatusCode::OK, "second recording succeeds");
    let (status, _value) = record(router.clone(), &token, VIDEO_C, 20).await;
    assert_eq!(status, StatusCode::OK, "third recording succeeds");

    let (status, value) = get_json(router.clone(), "/x/history", Some(&token)).await;
    assert_eq!(status, StatusCode::OK, "listing succeeds");
    let items = value["items"]
        .as_array()
        .expect("an items array is returned");
    assert_eq!(items.len(), 3, "all three watches are listed");
    let newest = format!("/watch?v={VIDEO_C}");
    assert_eq!(
        items[0]["url"].as_str(),
        Some(newest.as_str()),
        "the newest watch comes first"
    );
    assert_eq!(items[0]["position"], 20, "the stored position is returned");
    assert!(
        items[0]["watchedAt"].as_i64().unwrap_or(0) > 0,
        "a watch time is returned"
    );
    assert_eq!(items[0]["duration"], 600, "the stored duration is returned");
    assert!(
        value["nextBefore"].is_null(),
        "no next page with the default limit"
    );

    let (status, value) = get_json(router.clone(), "/x/history?limit=2", Some(&token)).await;
    assert_eq!(status, StatusCode::OK, "a limited listing succeeds");
    let items = value["items"]
        .as_array()
        .expect("an items array is returned");
    assert_eq!(items.len(), 2, "the limit caps the page");
    let next_before = value["nextBefore"]
        .as_i64()
        .expect("a next cursor is returned");
    assert!(next_before > 0, "the cursor is an epoch time");

    let before = format!("/x/history?limit=2&before={next_before}");
    let (status, value) = get_json(router.clone(), &before, Some(&token)).await;
    assert_eq!(status, StatusCode::OK, "the next page succeeds");
    let items = value["items"]
        .as_array()
        .expect("an items array is returned");
    assert_eq!(items.len(), 1, "the oldest watch is the last one");
    let oldest = format!("/watch?v={VIDEO_A}");
    assert_eq!(
        items[0]["url"].as_str(),
        Some(oldest.as_str()),
        "the oldest watch is on the second page"
    );
    assert!(value["nextBefore"].is_null(), "the last page has no cursor");
}

#[tokio::test]
#[ignore = "requires test database"]
async fn history_recording_is_a_noop_when_disabled() {
    let test_db = TestDb::new().await;
    let router = registration_app(&test_db);
    let token = register(router.clone(), "alice").await;
    let Some(user) = test_db
        .db()
        .user_by_username("alice")
        .await
        .expect("the lookup succeeds")
    else {
        panic!("the account exists");
    };
    test_db
        .db()
        .set_history_enabled(user.id, false)
        .await
        .expect("the switch turns");

    let (status, value) = record(router.clone(), &token, VIDEO_A, 42).await;
    assert_eq!(status, StatusCode::OK, "recording still succeeds");
    assert_eq!(value["message"], "ok", "recording is acknowledged");

    let (status, value) = get_json(router, "/x/history", Some(&token)).await;
    assert_eq!(status, StatusCode::OK, "listing succeeds");
    let items = value["items"]
        .as_array()
        .expect("an items array is returned");
    assert!(items.is_empty(), "no watch is stored while disabled");
}

#[tokio::test]
#[ignore = "requires test database"]
async fn history_is_isolated_between_users() {
    let test_db = TestDb::new().await;
    let router = registration_app(&test_db);
    let alice = register(router.clone(), "alice").await;
    let bob = register(router.clone(), "bob").await;

    let (status, _value) = record(router.clone(), &alice, VIDEO_A, 42).await;
    assert_eq!(status, StatusCode::OK, "alice records");
    let (status, _value) = record(router.clone(), &bob, VIDEO_B, 10).await;
    assert_eq!(status, StatusCode::OK, "bob records");

    let (_status, value) = get_json(router.clone(), "/x/history", Some(&alice)).await;
    let items = value["items"]
        .as_array()
        .expect("an items array is returned");
    assert_eq!(items.len(), 1, "alice sees only her watch");
    assert!(item_for(&value, VIDEO_A).is_some(), "it is her video");

    let (_status, value) = get_json(router, "/x/history", Some(&bob)).await;
    let items = value["items"]
        .as_array()
        .expect("an items array is returned");
    assert_eq!(items.len(), 1, "bob sees only his watch");
    assert!(item_for(&value, VIDEO_B).is_some(), "it is his video");
}

#[tokio::test]
#[ignore = "requires test database"]
async fn history_delete_one_and_clear() {
    let test_db = TestDb::new().await;
    let router = registration_app(&test_db);
    let token = register(router.clone(), "alice").await;

    let (status, _value) = record(router.clone(), &token, VIDEO_A, 42).await;
    assert_eq!(status, StatusCode::OK, "first recording succeeds");
    let (status, _value) = record(router.clone(), &token, VIDEO_B, 10).await;
    assert_eq!(status, StatusCode::OK, "second recording succeeds");

    let (status, value) = delete(
        router.clone(),
        &format!("/x/history/{VIDEO_A}"),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "deleting one watch succeeds");
    assert_eq!(value["message"], "ok", "deleting one is acknowledged");
    let (_status, value) = get_json(router.clone(), "/x/history", Some(&token)).await;
    let items = value["items"]
        .as_array()
        .expect("an items array is returned");
    assert_eq!(items.len(), 1, "only the other watch remains");
    assert!(
        item_for(&value, VIDEO_B).is_some(),
        "the remaining watch is the other one"
    );

    let (status, value) = delete(router.clone(), "/x/history", Some(&token)).await;
    assert_eq!(status, StatusCode::OK, "clearing succeeds");
    assert_eq!(value["message"], "ok", "clearing is acknowledged");
    let (_status, value) = get_json(router, "/x/history", Some(&token)).await;
    let items = value["items"]
        .as_array()
        .expect("an items array is returned");
    assert!(items.is_empty(), "no watches remain");
}

#[tokio::test]
#[ignore = "requires test database"]
async fn history_settings_round_trip() {
    let test_db = TestDb::new().await;
    let router = registration_app(&test_db);
    let token = register(router.clone(), "alice").await;

    let (status, value) = get_json(router.clone(), "/x/history/settings", Some(&token)).await;
    assert_eq!(status, StatusCode::OK, "reading succeeds");
    assert_eq!(value["enabled"], true, "history is on by default");

    let (status, value) = put(
        router.clone(),
        "/x/history/settings",
        r#"{"enabled": false}"#,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "disabling succeeds");
    assert_eq!(value["enabled"], false, "the response mirrors the switch");

    let (status, value) = get_json(router.clone(), "/x/history/settings", Some(&token)).await;
    assert_eq!(status, StatusCode::OK, "reading again succeeds");
    assert_eq!(value["enabled"], false, "the switch persisted");

    let (status, value) = put(
        router.clone(),
        "/x/history/settings",
        r#"{"enabled": true}"#,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "re-enabling succeeds");
    assert_eq!(value["enabled"], true, "the response mirrors the switch");

    let (status, value) = get_json(router, "/x/history/settings", Some(&token)).await;
    assert_eq!(status, StatusCode::OK, "reading finally succeeds");
    assert_eq!(value["enabled"], true, "the switch persisted again");
}

#[tokio::test]
#[ignore = "requires test database"]
async fn history_requires_authentication() {
    let test_db = TestDb::new().await;
    let router = registration_app(&test_db);

    let (status, value) = get_json(router.clone(), "/x/history", None).await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "listing without a session is 401"
    );
    assert_eq!(value["error"], INVALID_SESSION, "listing");

    let (status, value) = post(
        router.clone(),
        "/x/history",
        r#"{"videoId": "aBcDeFgHiJk", "position": 0}"#,
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "recording without a session is 401"
    );
    assert_eq!(value["error"], INVALID_SESSION, "recording");

    let (status, value) = get_json(router, "/x/history/settings", None).await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "reading settings without a session is 401"
    );
    assert_eq!(value["error"], INVALID_SESSION, "settings");
}

#[tokio::test]
#[ignore = "requires test database"]
async fn history_single_video_lookup() {
    let test_db = TestDb::new().await;
    let router = registration_app(&test_db);
    let alice = register(router.clone(), "alice").await;
    let bob = register(router.clone(), "bob").await;
    let path = format!("/x/history/{VIDEO_A}");

    let (status, _value) = get_json(router.clone(), &path, Some(&alice)).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "not watched yet");

    let (status, _value) = record(router.clone(), &alice, VIDEO_A, 42).await;
    assert_eq!(status, StatusCode::OK, "alice records");
    let (status, value) = get_json(router.clone(), &path, Some(&alice)).await;
    assert_eq!(status, StatusCode::OK, "{value}");
    assert_eq!(value["position"], 42);
    assert_eq!(value["url"], format!("/watch?v={VIDEO_A}"));
    assert_eq!(value["service"], "youtube");
    assert_eq!(value["id"], VIDEO_A, "named like the feed items");
    assert!(
        value["watchedAt"].as_i64().is_some_and(|at| at > 0),
        "{value}"
    );

    let (status, _value) = record(router.clone(), &alice, VIDEO_A, 99).await;
    assert_eq!(status, StatusCode::OK);
    let (_status, value) = get_json(router.clone(), &path, Some(&alice)).await;
    assert_eq!(value["position"], 99, "the latest position wins");

    let (status, _value) = get_json(router.clone(), &path, Some(&bob)).await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "another user's watch is not visible"
    );
    let (status, _value) = get_json(router.clone(), "/x/history/short", Some(&alice)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "a bad id");
    let (status, _value) = get_json(router, &path, None).await;
    assert_ne!(status, StatusCode::OK, "a session is required");
}
