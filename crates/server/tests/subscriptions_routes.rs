//! Integration tests for the subscription routes: /subscribe, /unsubscribe,
//! /subscribed, /subscriptions, /import and /subscriptions/unauthenticated.
//!
//! The unauthenticated routes need no database and no network; the account
//! routes need the test database and are marked ignored.

mod common;

use axum::Router;
use axum::body::Body;
use axum::http::Request;
use axum::http::StatusCode;
use axum::http::header;
use common::accounts::{
    INVALID_REQUEST, INVALID_SESSION, NOT_ENABLED, app, get_json, post, register, registration_app,
};
use db::TestDb;
use serde_json::json;
use server::server_config::ServerConfig;

const CHANNEL_A: &str = "UC01234567890123456789AB";
const CHANNEL_B: &str = "UC98765432101234567890CD";

/// POSTs /subscribe with the given channel id.
async fn subscribe(
    router: Router,
    token: &str,
    channel_id: &str,
) -> (StatusCode, serde_json::Value) {
    post(
        router,
        "/subscribe",
        &json!({"channelId": channel_id}).to_string(),
        Some(token),
    )
    .await
}

/// POSTs /unsubscribe with the given channel id.
async fn unsubscribe(
    router: Router,
    token: &str,
    channel_id: &str,
) -> (StatusCode, serde_json::Value) {
    post(
        router,
        "/unsubscribe",
        &json!({"channelId": channel_id}).to_string(),
        Some(token),
    )
    .await
}

/// GETs /subscribed for the given channel id.
async fn subscribed(
    router: Router,
    token: &str,
    channel_id: &str,
) -> (StatusCode, serde_json::Value) {
    get_json(
        router,
        &format!("/subscribed?channelId={channel_id}"),
        Some(token),
    )
    .await
}

/// POSTs /import with the given ids and override flag.
async fn import(
    router: Router,
    token: &str,
    ids: &[&str],
    override_flag: bool,
) -> (StatusCode, serde_json::Value) {
    post(
        router,
        &format!("/import?override={override_flag}"),
        &json!(ids).to_string(),
        Some(token),
    )
    .await
}

/// GETs /subscriptions.
async fn subscriptions(router: Router, token: &str) -> (StatusCode, serde_json::Value) {
    get_json(router, "/subscriptions", Some(token)).await
}

#[tokio::test]
async fn auth_routes_are_disabled_without_database() {
    let router = app(&ServerConfig::default(), None);
    let (status, value) = post(
        router,
        "/subscribe",
        &json!({"channelId": CHANNEL_A}).to_string(),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "POST /subscribe is 404");
    assert_eq!(value["error"], NOT_ENABLED);

    let (status, _value) = post(
        app(&ServerConfig::default(), None),
        "/unsubscribe",
        &json!({"channelId": CHANNEL_A}).to_string(),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "POST /unsubscribe is 404");

    let (status, _value) = get_json(
        app(&ServerConfig::default(), None),
        &format!("/subscribed?channelId={CHANNEL_A}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "GET /subscribed is 404");

    let (status, _value) =
        get_json(app(&ServerConfig::default(), None), "/subscriptions", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "GET /subscriptions is 404");

    let (status, _value) = post(app(&ServerConfig::default(), None), "/import", "[]", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "POST /import is 404");
}

#[tokio::test]
async fn unauthenticated_subscriptions_empty_without_channels() {
    let (status, value) = get_json(
        app(&ServerConfig::default(), None),
        "/subscriptions/unauthenticated",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value, json!([]), "an empty list is returned");
}

#[tokio::test]
async fn unauthenticated_post_rejects_too_many_ids() {
    let ids: Vec<String> = (0..501).map(|n| format!("UC{n:022}")).collect();
    let (status, value) = post(
        app(&ServerConfig::default(), None),
        "/subscriptions/unauthenticated",
        &json!(ids).to_string(),
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "more than 500 ids is rejected"
    );
    assert_eq!(value["error"], INVALID_REQUEST);
}

#[tokio::test]
async fn unauthenticated_get_returns_fallback_items() {
    let path = format!("/subscriptions/unauthenticated?channels={CHANNEL_A},{CHANNEL_B}");
    let (status, value) = get_json(app(&ServerConfig::default(), None), &path, None).await;
    assert_eq!(status, StatusCode::OK);
    let items = value.as_array().expect("an array is returned");
    assert_eq!(items.len(), 2, "both valid ids are returned");
    assert_eq!(items[0]["url"], format!("/channel/{CHANNEL_A}"));
    assert_eq!(
        items[0]["name"], CHANNEL_A,
        "a failed fetch falls back to the id"
    );
    assert_eq!(items[0]["avatar"], serde_json::Value::Null);
    assert_eq!(items[0]["verified"], false);
    assert_eq!(items[1]["url"], format!("/channel/{CHANNEL_B}"));
}

#[tokio::test]
async fn unauthenticated_get_skips_invalid_ids() {
    let path = format!("/subscriptions/unauthenticated?channels={CHANNEL_A},not-a-channel,");
    let (status, value) = get_json(app(&ServerConfig::default(), None), &path, None).await;
    assert_eq!(status, StatusCode::OK);
    let items = value.as_array().expect("an array is returned");
    assert_eq!(items.len(), 1, "only the valid id is returned");
    assert_eq!(items[0]["url"], format!("/channel/{CHANNEL_A}"));
}

#[tokio::test]
#[ignore = "requires test database"]
async fn subscribe_then_subscribed_is_true() {
    let test_db = TestDb::new().await;
    let token = register(registration_app(&test_db), "alice").await;
    let (status, value) = subscribe(registration_app(&test_db), &token, CHANNEL_A).await;
    assert_eq!(status, StatusCode::OK, "the subscribe succeeds");
    assert_eq!(value["message"], "ok");

    let (status, value) = subscribed(registration_app(&test_db), &token, CHANNEL_A).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value["subscribed"], true);

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn unsubscribe_clears_subscription() {
    let test_db = TestDb::new().await;
    let token = register(registration_app(&test_db), "alice").await;
    let (status, _value) = subscribe(registration_app(&test_db), &token, CHANNEL_A).await;
    assert_eq!(status, StatusCode::OK);

    let (status, _value) = unsubscribe(registration_app(&test_db), &token, CHANNEL_A).await;
    assert_eq!(status, StatusCode::OK, "the unsubscribe succeeds");

    let (status, value) = subscribed(registration_app(&test_db), &token, CHANNEL_A).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value["subscribed"], false, "the subscription is cleared");

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn subscribe_is_idempotent() {
    let test_db = TestDb::new().await;
    let token = register(registration_app(&test_db), "alice").await;
    let (first, _value) = subscribe(registration_app(&test_db), &token, CHANNEL_A).await;
    let (second, _value) = subscribe(registration_app(&test_db), &token, CHANNEL_A).await;
    assert_eq!(first, StatusCode::OK, "the first subscribe succeeds");
    assert_eq!(second, StatusCode::OK, "a repeat subscribe succeeds");

    let (status, value) = subscriptions(registration_app(&test_db), &token).await;
    assert_eq!(status, StatusCode::OK);
    let items = value.as_array().expect("an array is returned");
    assert_eq!(items.len(), 1, "the subscription is stored once");

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn subscribe_rejects_invalid_channel() {
    let test_db = TestDb::new().await;
    let token = register(registration_app(&test_db), "alice").await;
    let (status, value) = subscribe(registration_app(&test_db), &token, "not-a-channel").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(value["error"], INVALID_REQUEST);

    let (status, _value) = post(
        registration_app(&test_db),
        "/subscribe",
        &json!({}).to_string(),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "a missing id is rejected");

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn subscribed_requires_authentication() {
    let test_db = TestDb::new().await;
    let (status, value) = get_json(
        app(&ServerConfig::default(), Some(test_db.db().clone())),
        &format!("/subscribed?channelId={CHANNEL_A}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(value["error"], INVALID_SESSION);

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn import_override_replaces() {
    let test_db = TestDb::new().await;
    let token = register(registration_app(&test_db), "alice").await;
    let (status, _value) = import(registration_app(&test_db), &token, &[CHANNEL_A], false).await;
    assert_eq!(status, StatusCode::OK, "the first import succeeds");
    let (status, _value) = import(registration_app(&test_db), &token, &[CHANNEL_B], true).await;
    assert_eq!(status, StatusCode::OK, "the override import succeeds");

    let (status, value) = subscriptions(registration_app(&test_db), &token).await;
    assert_eq!(status, StatusCode::OK);
    let items = value.as_array().expect("an array is returned");
    assert_eq!(items.len(), 1, "only the imported channel remains");
    assert_eq!(items[0]["url"], format!("/channel/{CHANNEL_B}"));

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn import_merge_keeps() {
    let test_db = TestDb::new().await;
    let token = register(registration_app(&test_db), "alice").await;
    let (status, _value) = import(registration_app(&test_db), &token, &[CHANNEL_A], false).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _value) = import(registration_app(&test_db), &token, &[CHANNEL_B], false).await;
    assert_eq!(status, StatusCode::OK);

    let (status, value) = subscriptions(registration_app(&test_db), &token).await;
    assert_eq!(status, StatusCode::OK);
    let items = value.as_array().expect("an array is returned");
    assert_eq!(items.len(), 2, "both imported channels are kept");

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn import_skips_invalid_ids() {
    let test_db = TestDb::new().await;
    let token = register(registration_app(&test_db), "alice").await;
    let (status, value) = import(
        registration_app(&test_db),
        &token,
        &[CHANNEL_A, "bad", ""],
        false,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "invalid ids are skipped silently");
    assert_eq!(value["message"], "ok");

    let (status, value) = subscriptions(registration_app(&test_db), &token).await;
    assert_eq!(status, StatusCode::OK);
    let items = value.as_array().expect("an array is returned");
    assert_eq!(items.len(), 1, "only the valid id is stored");

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn subscriptions_sorted_by_name() {
    let test_db = TestDb::new().await;
    let token = register(registration_app(&test_db), "alice").await;
    let (status, _value) = subscribe(registration_app(&test_db), &token, CHANNEL_A).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _value) = subscribe(registration_app(&test_db), &token, CHANNEL_B).await;
    assert_eq!(status, StatusCode::OK);

    let user = test_db
        .db()
        .user_by_username("alice")
        .await
        .expect("the lookup succeeds")
        .expect("the user exists");
    test_db
        .db()
        .set_subscription_meta(user.id, "youtube", CHANNEL_A, "Zebra Channel", None, false)
        .await
        .expect("the metadata is stored");
    test_db
        .db()
        .set_subscription_meta(user.id, "youtube", CHANNEL_B, "alpha Channel", None, false)
        .await
        .expect("the metadata is stored");

    let (status, value) = subscriptions(registration_app(&test_db), &token).await;
    assert_eq!(status, StatusCode::OK);
    let items = value.as_array().expect("an array is returned");
    assert_eq!(items.len(), 2);
    assert_eq!(
        items[0]["name"], "alpha Channel",
        "the list is sorted by name"
    );
    assert_eq!(items[1]["name"], "Zebra Channel");

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn subscriptions_empty_is_empty_array() {
    let test_db = TestDb::new().await;
    let token = register(registration_app(&test_db), "alice").await;
    let (status, value) = subscriptions(registration_app(&test_db), &token).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value, json!([]), "an empty array is returned");

    test_db.drop_schema().await;
}

/// The `Cache-Control` of a signed-in GET to `path`, which must succeed.
async fn cache_control_of(router: Router, path: &str, token: &str) -> Option<String> {
    use tower::ServiceExt;
    let request = Request::builder()
        .method("GET")
        .uri(path)
        .header(header::AUTHORIZATION, token)
        .body(Body::empty())
        .expect("the request builds");
    let response = router.oneshot(request).await.expect("the request succeeds");
    assert_eq!(response.status(), StatusCode::OK, "{path} succeeds");
    response
        .headers()
        .get(header::CACHE_CONTROL)
        .map(|value| value.to_str().expect("cache-control is ASCII").to_owned())
}

#[tokio::test]
#[ignore = "requires test database"]
async fn subscription_answers_are_never_stored() {
    let test_db = TestDb::new().await;
    let token = register(registration_app(&test_db), "alice").await;
    for path in [
        "/subscriptions".to_owned(),
        format!("/subscribed?channelId={CHANNEL_A}"),
    ] {
        assert_eq!(
            cache_control_of(registration_app(&test_db), &path, &token).await,
            Some("private, no-store".to_owned()),
            "{path} is the caller's own answer"
        );
    }

    test_db.drop_schema().await;
}
