//! `GET /x/app/v1/me` (api-app-1): the account, its YouTube and Twitch
//! state and the server's features; and what comes with it on every `/x/`
//! route: a stable error `code` and `private, no-store` on per-user answers.

mod common;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use db::TestDb;
use serde_json::{Value, json};
use server::server_config::ServerConfig;
use tower::ServiceExt;

use common::accounts::{app, get_json, post, put, register};

const PATH: &str = "/x/app/v1/me";

/// A fake secret: it turns the cookie and Twitch features on.
const TOKEN_KEY: &str = "test-token-key-that-is-at-least-32-chars";

fn router(test_db: &TestDb, token_key: Option<&str>, login_required: bool) -> Router {
    let mut config = ServerConfig::default();
    config.accounts.registration_enabled = true;
    config.accounts.login_required = login_required;
    config.twitch.token_key = token_key.map(str::to_owned);
    app(&config, Some(test_db.db().clone()))
}

async fn signed_in(router: &Router, name: &str) -> String {
    format!("Bearer {}", register(router.clone(), name).await)
}

/// The status, `Cache-Control` and JSON body of a GET.
async fn get(router: &Router, path: &str, auth: Option<&str>) -> (StatusCode, String, Value) {
    let mut builder = Request::get(path);
    if let Some(value) = auth {
        builder = builder.header(header::AUTHORIZATION, value);
    }
    let request = builder.body(Body::empty()).expect("the request builds");
    let response = router
        .clone()
        .oneshot(request)
        .await
        .expect("the request succeeds");
    let status = response.status();
    let cache = response
        .headers()
        .get(header::CACHE_CONTROL)
        .map(|value| value.to_str().expect("text").to_owned())
        .unwrap_or_default();
    let bytes = to_bytes(response.into_body(), 64 * 1024)
        .await
        .expect("the body reads");
    let body = serde_json::from_slice(&bytes).expect("JSON");
    (status, cache, body)
}

#[tokio::test]
#[ignore = "requires test database"]
async fn it_describes_the_account_and_the_server() {
    let test_db = TestDb::new().await;
    let router = router(&test_db, Some(TOKEN_KEY), false);
    let auth = signed_in(&router, "alice").await;

    let (status, cache, me) = get(&router, PATH, Some(&auth)).await;
    assert_eq!(status, StatusCode::OK, "{me}");
    assert_eq!(cache, "private, no-store", "a per-user answer");
    assert_eq!(me["account"]["name"], "alice");
    assert_eq!(me["account"]["isAdmin"], false);
    assert_eq!(me["account"]["historyEnabled"], true);
    assert_eq!(
        me["youtube"],
        json!({ "state": "none", "savedAt": null, "renewedAt": null })
    );
    assert_eq!(
        me["twitch"],
        json!({ "linkedLogin": null, "adFreeLogin": null })
    );
    let features = &me["server"]["features"];
    assert_eq!(features["youtubeCookies"], true, "{features}");
    assert_eq!(features["twitchChatSend"], true, "{features}");
    assert_eq!(features["sessionKeeper"], false, "{features}");
    assert_eq!(features["videoDownload"], false, "{features}");
    let (_, config) = get_json(router.clone(), "/config", None).await;
    assert_eq!(me["server"]["extensions"], config["extensions"]);
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn the_youtube_state_follows_the_saved_cookies() {
    let test_db = TestDb::new().await;
    let router = router(&test_db, Some(TOKEN_KEY), false);
    let alice = signed_in(&router, "alice").await;
    let bob = signed_in(&router, "bob").await;

    let cookies = json!({ "cookies": "SAPISID=fake-sapisid; SID=fake-sid" }).to_string();
    let (status, stored) = put(router.clone(), "/x/youtube/cookies", &cookies, Some(&alice)).await;
    assert_eq!(status, StatusCode::OK, "{stored}");
    let (_, _, me) = get(&router, PATH, Some(&alice)).await;
    assert_eq!(me["youtube"]["state"], "saved", "no keeper runs here");
    assert_eq!(me["youtube"]["savedAt"], stored["updatedAt"]);
    assert!(!me.to_string().contains("fake-s"), "never the cookie");

    let id = me["account"]["id"].as_str().expect("an id");
    let user = uuid::Uuid::parse_str(id).expect("a UUID");
    test_db
        .db()
        .record_youtube_cookie_test(user, db::YouTubeCookieTest::Expired)
        .await
        .expect("recorded");
    let (_, _, me) = get(&router, PATH, Some(&alice)).await;
    assert_eq!(me["youtube"]["state"], "expired");

    let (_, _, other) = get(&router, PATH, Some(&bob)).await;
    assert_eq!(
        other["youtube"]["state"], "none",
        "each user sees their own"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn features_without_a_secret_are_off() {
    let test_db = TestDb::new().await;
    let router = router(&test_db, None, false);
    let auth = signed_in(&router, "alice").await;
    let (_, _, me) = get(&router, PATH, Some(&auth)).await;
    assert_eq!(me["youtube"]["state"], "unavailable");
    assert_eq!(me["server"]["features"]["youtubeCookies"], false);
    assert_eq!(me["server"]["features"]["twitchChatSend"], false);
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn only_a_login_session_may_ask() {
    let test_db = TestDb::new().await;
    let router = router(&test_db, None, false);
    let auth = signed_in(&router, "alice").await;
    let (_, key) = post(
        router.clone(),
        "/x/api-keys",
        r#"{"name":"test"}"#,
        Some(&auth),
    )
    .await;
    let key = format!("Key {}", key["key"].as_str().expect("a key"));
    for auth in [None, Some("Bearer 0000"), Some(key.as_str())] {
        let (status, cache, body) = get(&router, PATH, auth).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
        assert_eq!(body["code"], "login_required", "{body}");
        assert_eq!(cache, "private, no-store");
    }
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn the_login_gate_answers_a_code_on_extended_routes_only() {
    let test_db = TestDb::new().await;
    let router = router(&test_db, None, true);
    let (status, _, body) = get(&router, "/x/streams/youtube/dQw4w9WgXcQ", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["code"], "login_required", "{body}");
    let (status, _, body) = get(&router, "/streams/dQw4w9WgXcQ", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert!(body.get("code").is_none(), "Piped shape: {body}");
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn per_user_routes_are_never_cached() {
    let test_db = TestDb::new().await;
    let router = router(&test_db, Some(TOKEN_KEY), false);
    let auth = signed_in(&router, "alice").await;
    for path in [
        "/x/feed",
        "/x/live",
        "/x/history",
        "/x/history/settings",
        "/x/subscriptions",
        "/x/preferences",
        "/x/playlist-prefs",
        "/x/youtube/cookies",
        "/x/api-keys",
    ] {
        let (status, cache, body) = get(&router, path, Some(&auth)).await;
        assert_eq!(status, StatusCode::OK, "{path}: {body}");
        assert!(cache.contains("no-store"), "{path}: {cache:?}");
    }
    test_db.drop_schema().await;
}

#[tokio::test]
async fn only_extended_errors_carry_a_code() {
    let router = app(&ServerConfig::default(), None);
    let (status, _, body) = get(&router, "/x/streams/youtube/bad", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalid_request", "{body}");
    let (status, _, body) = get(&router, "/streams/bad", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body.get("code").is_none(), "Piped shape: {body}");
}
