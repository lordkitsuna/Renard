//! Route tests for a user's own YouTube cookies (yt-auth-3) under
//! `/x/youtube/cookies`: storing (validated, never echoed), status,
//! removal, the rate-limited test, and the refusals (no database, no key,
//! API keys). Cookie values are fakes; the stub extractor answers a
//! signed-in fetch by the fake `SAPISID` value.

mod common;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use db::TestDb;
use serde_json::json;
use server::server_config::ServerConfig;
use tower::ServiceExt;

use common::accounts::{NOT_ENABLED, app, delete_text, get_json, post, put, register};

const PATH: &str = "/x/youtube/cookies";
const TEST_PATH: &str = "/x/youtube/cookies/test";

/// A configuration with registration on and a (fake) sealing secret.
fn config_with_key() -> ServerConfig {
    let mut config = ServerConfig::default();
    config.accounts.registration_enabled = true;
    config.twitch.token_key = Some("test-token-key-that-is-at-least-32-chars".to_owned());
    config
}

fn store_body(cookies: &str) -> String {
    json!({ "cookies": cookies }).to_string()
}

async fn signed_in(router: &Router, name: &str) -> String {
    format!("Bearer {}", register(router.clone(), name).await)
}

#[tokio::test]
async fn cookies_are_absent_without_a_database() {
    let router = app(&config_with_key(), None);
    let (status, body) = get_json(router, PATH, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["error"], NOT_ENABLED);
}

#[tokio::test]
#[ignore = "requires test database"]
async fn cookies_are_off_without_a_secret() {
    let test_db = TestDb::new().await;
    let mut config = ServerConfig::default();
    config.accounts.registration_enabled = true;
    let router = app(&config, Some(test_db.db().clone()));
    let auth = signed_in(&router, "alice").await;
    let (status, _) = get_json(router.clone(), PATH, Some(&auth)).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    let (_, config) = get_json(router, "/config", None).await;
    assert!(
        !config["extensions"].to_string().contains("youtubeCookies"),
        "not advertised without a secret"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn store_status_and_remove() {
    let test_db = TestDb::new().await;
    let router = app(&config_with_key(), Some(test_db.db().clone()));
    let auth = signed_in(&router, "alice").await;

    let (_, config) = get_json(router.clone(), "/config", None).await;
    assert!(
        config["extensions"].to_string().contains("youtubeCookies"),
        "advertised with a database and a secret: {config}"
    );

    let (status, body) = get_json(router.clone(), PATH, Some(&auth)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["stored"], false);

    let (status, body) = put(
        router.clone(),
        PATH,
        &store_body("PREF=only-a-pref-value"),
        Some(&auth),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "no sign-in cookies");
    assert!(
        !body.to_string().contains("only-a-pref-value"),
        "the error never echoes a value: {body}"
    );

    let (status, body) = put(
        router.clone(),
        PATH,
        &store_body("SAPISID=good-fake-value; SID=sid-fake-value"),
        Some(&auth),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["stored"], true);
    assert!(body["updatedAt"].is_number());
    assert!(body["lastTestResult"].is_null());
    assert!(
        !body.to_string().contains("good-fake-value"),
        "the cookie is never returned: {body}"
    );

    let (status, body) = get_json(router.clone(), PATH, Some(&auth)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["stored"], true);

    let (status, _, _) = delete_text(router.clone(), PATH, "", Some(&auth)).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, body) = get_json(router.clone(), PATH, Some(&auth)).await;
    assert_eq!(body["stored"], false);
    let (status, _) = post(router, TEST_PATH, "", Some(&auth)).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "nothing to test");

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn the_test_records_a_verdict_and_is_rate_limited() {
    let test_db = TestDb::new().await;
    let router = app(&config_with_key(), Some(test_db.db().clone()));
    let alice = signed_in(&router, "alice").await;
    let bob = signed_in(&router, "bob").await;
    put(
        router.clone(),
        PATH,
        &store_body("SAPISID=good; SID=s"),
        Some(&alice),
    )
    .await;
    put(
        router.clone(),
        PATH,
        &store_body("SAPISID=expired; SID=s"),
        Some(&bob),
    )
    .await;

    let (status, body) = post(router.clone(), TEST_PATH, "", Some(&alice)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["result"], "working");
    let (_, status_body) = get_json(router.clone(), PATH, Some(&alice)).await;
    assert_eq!(status_body["lastTestResult"], "working");
    assert!(status_body["lastTestAt"].is_number());

    // A second test within the minute is refused with Retry-After.
    let response = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(TEST_PATH)
                .header(header::AUTHORIZATION, &alice)
                .body(Body::empty())
                .expect("request builds"),
        )
        .await
        .expect("router answers");
    assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
    assert!(response.headers().contains_key(header::RETRY_AFTER));
    let _ = to_bytes(response.into_body(), 4096).await;

    // Bob's own slot is free; his cookie is rejected → expired.
    let (status, body) = post(router.clone(), TEST_PATH, "", Some(&bob)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["result"], "expired");

    // Replacing the cookie clears the old verdict.
    let (_, body) = put(
        router,
        PATH,
        &store_body("SAPISID=other; SID=s"),
        Some(&alice),
    )
    .await;
    assert!(body["lastTestResult"].is_null(), "{body}");

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn api_keys_cannot_manage_cookies() {
    let test_db = TestDb::new().await;
    let router = app(&config_with_key(), Some(test_db.db().clone()));
    let auth = signed_in(&router, "alice").await;
    let (status, body) = post(
        router.clone(),
        "/x/api-keys",
        &json!({"name": "phone"}).to_string(),
        Some(&auth),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let key = format!("Key {}", body["key"].as_str().expect("the key"));
    let (status, _) = get_json(router, PATH, Some(&key)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "session sign-in only");
    test_db.drop_schema().await;
}
