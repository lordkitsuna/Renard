//! `GET /x/app/v1/watch/{videoId}` (api-app-3): the watch bundle, fetched
//! as the viewer, and complete also when the extra sources are down; and
//! `POST /x/app/v1/progress`, the progress of an app that was offline.

mod common;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use db::TestDb;
use relay::RelayConfig;
use serde_json::{Value, json};
use server::app::app_with_database;
use server::server_config::ServerConfig;
use tower::ServiceExt;

use common::accounts::{delete, get_json, post, put, register};
use common::{
    BOT_WALLED_TITLE, BOT_WALLED_VIDEO, MEMBERS_ONLY_VIDEO, StubExtractor, WATCHABLE_TITLE,
    WATCHABLE_VIDEO,
};

/// Refuses connections at once.
const DOWN: &str = "http://127.0.0.1:1";

/// The app with every extra source down, so that no test leaves the machine.
fn router(test_db: &TestDb) -> Router {
    let mut config = ServerConfig::default();
    config.accounts.registration_enabled = true;
    config.proxy.hash_secret = Some("watch-test-secret".to_owned());
    let relay = RelayConfig {
        sponsorblock_servers: vec![DOWN.to_owned()],
        ryd_url: DOWN.to_owned(),
        ..RelayConfig::default()
    };
    let database = Some(test_db.db().clone());
    app_with_database(&config, StubExtractor, relay, database)
}

async fn watch(router: &Router, id: &str, auth: &str) -> (StatusCode, Value) {
    let path = format!("/x/app/v1/watch/{id}");
    get_json(router.clone(), &path, Some(auth)).await
}

#[tokio::test]
#[ignore = "requires test database"]
async fn the_bundle_is_complete_without_the_extras() {
    let test_db = TestDb::new().await;
    let router = router(&test_db);
    let auth = format!("Bearer {}", register(router.clone(), "alice").await);

    let request = Request::builder()
        .uri(format!("/x/app/v1/watch/{WATCHABLE_VIDEO}"))
        .header(header::AUTHORIZATION, &auth)
        .body(Body::empty())
        .expect("the request builds");
    let response = router.clone().oneshot(request).await;
    let headers = response.expect("the request runs").headers().clone();
    assert_eq!(headers[header::CACHE_CONTROL], "private, no-store");

    let (status, body) = watch(&router, WATCHABLE_VIDEO, &auth).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["title"], WATCHABLE_TITLE);
    assert_eq!(body["kind"], "video");
    assert_eq!(body["media"]["type"], "dash");
    let url = body["media"]["url"].as_str().expect("a URL");
    assert!(
        url.ends_with(&format!("/x/dash/{WATCHABLE_VIDEO}.mpd")),
        "{url}"
    );
    assert_eq!(
        body["segments"],
        Value::Null,
        "SponsorBlock is down: unknown"
    );
    assert_eq!(body["position"], Value::Null, "never watched");

    let watched =
        json!({ "videoId": WATCHABLE_VIDEO, "position": 42, "duration": 100 }).to_string();
    let (status, answer) = post(router.clone(), "/x/history", &watched, Some(&auth)).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    let (_, body) = watch(&router, WATCHABLE_VIDEO, &auth).await;
    assert_eq!(body["position"], 42);
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn a_bot_check_is_passed_with_the_viewers_own_cookies() {
    let test_db = TestDb::new().await;
    let router = router(&test_db);
    let auth = format!("Bearer {}", register(router.clone(), "alice").await);

    let (status, body) = watch(&router, BOT_WALLED_VIDEO, &auth).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert_eq!(body["code"], "bot_check");

    let cookies = json!({ "cookies": "SAPISID=good; SID=s" }).to_string();
    let (status, answer) = put(router.clone(), "/x/youtube/cookies", &cookies, Some(&auth)).await;
    assert!(status.is_success(), "{answer}");
    let (status, body) = watch(&router, BOT_WALLED_VIDEO, &auth).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["title"], BOT_WALLED_TITLE);
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn refusals_have_a_code() {
    let test_db = TestDb::new().await;
    let router = router(&test_db);
    let auth = format!("Bearer {}", register(router.clone(), "alice").await);
    let cases = [
        (MEMBERS_ONLY_VIDEO, StatusCode::FORBIDDEN, "members_only"),
        ("not-an-id", StatusCode::BAD_REQUEST, "invalid_request"),
    ];
    for (id, status, code) in cases {
        let (answered, body) = watch(&router, id, &auth).await;
        assert_eq!(answered, status, "{id}: {body}");
        assert_eq!(body["code"], code, "{id}: {body}");
    }
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn late_progress_never_replaces_a_newer_position() {
    let test_db = TestDb::new().await;
    let router = router(&test_db);
    let auth = format!("Bearer {}", register(router.clone(), "alice").await);
    let report = async |position: i64, watched_at: i64| {
        let body = json!({ "entries": [{
            "videoId": WATCHABLE_VIDEO, "position": position, "duration": 100,
            "watchedAt": watched_at,
        }] })
        .to_string();
        let request = Request::post("/x/app/v1/progress")
            .header(header::AUTHORIZATION, &auth)
            .body(Body::from(body))
            .expect("the request builds");
        let response = router.clone().oneshot(request).await;
        let status = response.expect("the request runs").status();
        assert_eq!(status, StatusCode::NO_CONTENT);
        let path = format!("/x/history/{WATCHABLE_VIDEO}");
        get_json(router.clone(), &path, Some(&auth)).await.1
    };

    let first = report(30, 1_700_000_002_000).await;
    assert_eq!(first["position"], 30, "{first}");
    assert_eq!(first["title"], WATCHABLE_TITLE, "looked up: {first}");
    assert_eq!(report(10, 1_700_000_001_000).await["position"], 30, "older");
    assert_eq!(report(60, 1_700_000_003_000).await["position"], 60, "newer");
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn a_past_broadcast_resumes_and_stays_out_of_the_history() {
    let test_db = TestDb::new().await;
    let router = router(&test_db);
    let alice = format!("Bearer {}", register(router.clone(), "alice").await);
    let bob = format!("Bearer {}", register(router.clone(), "bob").await);
    let position = async |auth: &str| {
        let path = "/x/app/v1/progress/twitch/2233445566";
        get_json(router.clone(), path, Some(auth)).await.1["position"].clone()
    };
    assert!(position(&alice).await.is_null(), "never watched");

    let body = json!({ "entries": [{
        "service": "twitch", "videoId": "2233445566", "position": 4000, "duration": 9000,
        "watchedAt": 1_700_000_000_000_i64,
    }] });
    let request = Request::post("/x/app/v1/progress")
        .header(header::AUTHORIZATION, &alice)
        .body(Body::from(body.to_string()))
        .expect("the request builds");
    let response = router.clone().oneshot(request).await;
    let status = response.expect("the request runs").status();
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(position(&alice).await, 4000);
    assert!(position(&bob).await.is_null(), "another user's");

    let (_, history) = get_json(router.clone(), "/x/history", Some(&alice)).await;
    assert_eq!(history["items"], json!([]), "it lists YouTube videos");
    let (status, _) = delete(router.clone(), "/x/history", Some(&alice)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(position(&alice).await.is_null(), "cleared with the history");
    test_db.drop_schema().await;
}
