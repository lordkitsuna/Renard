//! Route tests for the login gate (`[accounts] login_required`): without
//! a Renard credential only the health check, `/config`, the login routes,
//! the UI's static files and the signed `/proxy` URLs answer; pages send
//! the browser to sign in, everything else is a 401. A session cookie, a
//! login token (header or `authToken` query) or an API key passes.

mod common;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Request, StatusCode, header};
use db::TestDb;
use relay::RelayConfig;
use server::app::app_with_database;
use server::server_config::ServerConfig;
use tower::ServiceExt;

use common::accounts::register;

async fn send(
    router: &Router,
    method: &str,
    path: &str,
    headers: &[(header::HeaderName, String)],
    body: &str,
) -> (StatusCode, HeaderMap, String) {
    let mut builder = Request::builder()
        .method(method)
        .uri(path)
        .header(header::HOST, "localhost")
        .header(header::ORIGIN, "http://localhost")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
    for (name, value) in headers {
        builder = builder.header(name, value);
    }
    let response = router
        .clone()
        .oneshot(
            builder
                .body(Body::from(body.to_owned()))
                .expect("request builds"),
        )
        .await
        .expect("request succeeds");
    let status = response.status();
    let out = response.headers().clone();
    let bytes = to_bytes(response.into_body(), 512 * 1024)
        .await
        .expect("body reads");
    (status, out, String::from_utf8_lossy(&bytes).into_owned())
}

fn db_app(test_db: &TestDb, login_required: bool) -> Router {
    let mut config = ServerConfig::default();
    config.accounts.registration_enabled = true;
    config.accounts.login_required = login_required;
    app_with_database(
        &config,
        common::StubExtractor,
        RelayConfig::default(),
        Some(test_db.db().clone()),
    )
}

/// Registers `name`: its bearer token and its web session cookie.
async fn account(router: &Router, name: &str) -> (String, String) {
    let token = register(router.clone(), name).await;
    let login = format!("username={name}&password=correct+horse+battery");
    let (status, headers, _) = send(router, "POST", "/ui/login", &[], &login).await;
    assert_eq!(status, StatusCode::SEE_OTHER, "the login redirects");
    let cookie = headers[header::SET_COOKIE].to_str().expect("text");
    let pair = cookie.split(';').next().expect("pair").to_owned();
    (token, pair)
}

#[tokio::test]
#[ignore = "requires test database"]
async fn without_a_login_only_the_public_routes_answer() {
    let test_db = TestDb::new().await;
    let router = db_app(&test_db, true);
    for path in ["/healthcheck", "/config", "/ui/login", "/ui/static/app.css"] {
        let (status, _, _) = send(&router, "GET", path, &[], "").await;
        assert_eq!(status, StatusCode::OK, "{path} stays public");
    }
    // A signed proxy URL is the proxy's business (here: unsigned, refused
    // by the proxy itself, never by the gate).
    let (status, _, body) = send(&router, "GET", "/proxy/vi/abc/default.jpg", &[], "").await;
    assert!(!body.contains("requires signing in"), "{status} {body}");

    let (status, _, body) = send(&router, "GET", "/streams/dQw4w9WgXcQ", &[], "").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert!(body.contains("requires signing in"), "{body}");
    let (status, _, _) = send(&router, "GET", "/search?q=x&filter=all", &[], "").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, headers, _) = send(&router, "GET", "/ui/watch?v=dQw4w9WgXcQ", &[], "").await;
    assert_eq!(
        status,
        StatusCode::SEE_OTHER,
        "a page sends the browser to sign in"
    );
    assert_eq!(
        headers[header::LOCATION],
        "/ui/login?next=%2Fui%2Fwatch%3Fv%3DdQw4w9WgXcQ"
    );

    // A wrong token is no login.
    let wrong = [(header::AUTHORIZATION, "not-a-session".to_owned())];
    let (status, _, _) = send(&router, "GET", "/streams/dQw4w9WgXcQ", &wrong, "").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

/// fix-login-limit: the LibreTube sync client must be able to read /meta
/// and sign in (or register) on a gated instance.
#[tokio::test]
#[ignore = "requires test database"]
async fn the_libretube_sign_in_routes_stay_open() {
    let test_db = TestDb::new().await;
    let router = db_app(&test_db, true);
    let (status, _, _) = send(&router, "GET", "/meta", &[], "").await;
    assert_eq!(status, StatusCode::OK, "/meta stays public");
    let account = r#"{"name":"lt","password":"correct horse battery"}"#;
    for path in ["/v1/account/register", "/v1/account/login/"] {
        let (status, _, body) = send(&router, "POST", path, &[], account).await;
        assert_eq!(
            status,
            StatusCode::OK,
            "{path} answers past the gate: {body}"
        );
        assert!(body.contains("jwt"), "{path} signs in: {body}");
    }
    // Everything else under /v1 still needs the login.
    let (status, _, _) = send(&router, "GET", "/v1/subscriptions/", &[], "").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn every_renard_credential_passes_the_gate() {
    let test_db = TestDb::new().await;
    let router = db_app(&test_db, true);
    let (token, cookie) = account(&router, "alice").await;

    let header_token = [(header::AUTHORIZATION, token.clone())];
    let (status, _, _) = send(&router, "GET", "/streams/dQw4w9WgXcQ", &header_token, "").await;
    assert_ne!(status, StatusCode::UNAUTHORIZED, "the login token passes");

    let path = format!("/feed?authToken={token}");
    let (status, _, _) = send(&router, "GET", &path, &[], "").await;
    assert_ne!(
        status,
        StatusCode::UNAUTHORIZED,
        "the feed's authToken passes"
    );

    let with_cookie = [(header::COOKIE, cookie)];
    let (status, _, _) = send(&router, "GET", "/ui/", &with_cookie, "").await;
    assert_eq!(status, StatusCode::OK, "the web session passes");

    // An API key made with that login passes on its own.
    let (status, _, body) = send(
        &router,
        "POST",
        "/x/api-keys",
        &[
            (header::AUTHORIZATION, token),
            (header::CONTENT_TYPE, "application/json".to_owned()),
        ],
        r#"{"name":"phone"}"#,
    )
    .await;
    assert!(status.is_success(), "{status} {body}");
    let created: serde_json::Value = serde_json::from_str(&body).expect("json");
    let key = created["key"]
        .as_str()
        .expect("the key is shown once")
        .to_owned();
    let with_key = [(header::AUTHORIZATION, format!("Key {key}"))];
    let (status, _, _) = send(&router, "GET", "/streams/dQw4w9WgXcQ", &with_key, "").await;
    assert_ne!(status, StatusCode::UNAUTHORIZED, "the API key passes");
}

#[tokio::test]
#[ignore = "requires test database"]
async fn without_the_setting_nothing_changes() {
    let test_db = TestDb::new().await;
    let router = db_app(&test_db, false);
    let (status, _, _) = send(&router, "GET", "/streams/dQw4w9WgXcQ", &[], "").await;
    assert_ne!(status, StatusCode::UNAUTHORIZED);
    let (status, headers, _) = send(&router, "GET", "/ui/watch?v=dQw4w9WgXcQ", &[], "").await;
    let to_sign_in = headers.get(header::LOCATION).is_some_and(|location| {
        location
            .to_str()
            .unwrap_or_default()
            .starts_with("/ui/login")
    });
    assert!(!to_sign_in, "{status}: a visitor is not sent to sign in");
}

/// decisions-e: a feed token passes the gate on `/feed/rss` only.
#[tokio::test]
#[ignore = "requires test database"]
async fn a_feed_token_passes_the_gate_only_for_the_rss_feed() {
    let test_db = TestDb::new().await;
    let router = db_app(&test_db, true);
    let (token, _cookie) = account(&router, "alice").await;
    let bearer = [(header::AUTHORIZATION, token)];
    let (status, _, body) = send(&router, "POST", "/x/feed-token", &bearer, "").await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let made: serde_json::Value = serde_json::from_str(&body).expect("JSON");
    let feed_token = made["token"].as_str().expect("a token");

    let rss = format!("/feed/rss?authToken={feed_token}");
    let (status, _, body) = send(&router, "GET", &rss, &[], "").await;
    assert!(
        !body.contains("requires signing in"),
        "the gate lets the feed token through: {status} {body}"
    );
    let json_feed = format!("/feed?authToken={feed_token}");
    let streams = format!("/streams/dQw4w9WgXcQ?authToken={feed_token}");
    for path in [json_feed.as_str(), streams.as_str()] {
        let (status, _, body) = send(&router, "GET", path, &[], "").await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{path}: {body}");
        assert!(body.contains("requires signing in"), "{path}: {body}");
    }
    let header_token = [(header::AUTHORIZATION, feed_token.to_owned())];
    let (status, _, _) = send(&router, "GET", "/feed/rss", &header_token, "").await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "in a header the feed token is no login"
    );
    test_db.drop_schema().await;
}
