//! Route tests for the settings page and its API keys section: the
//! sign-in redirect, the key list, the create form (once-shown key), the
//! revoke form and the CSRF checks. The no-database response needs no
//! test database; the signed-in responses use it and are marked ignored.

mod common;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Request, StatusCode, header};
use db::TestDb;
use relay::RelayConfig;
use server::app::app_with_database;
use server::server_config::ServerConfig;
use tower::ServiceExt;

use common::StubExtractor;
use common::accounts::register;

const CORRECT_LOGIN: &str = "username=alice&password=correct+horse+battery";
const CROSS_SITE: &str = "Cross-site request rejected.";
const INVALID_CSRF: &str = "Invalid CSRF token.";

/// Sends a form-encoded request to the router with the given `Origin` and
/// `rp_session` cookie (when not `None`) and returns the status, the
/// response headers and the body text.
async fn send(
    router: &Router,
    method: &str,
    path: &str,
    origin: Option<&str>,
    cookie: Option<&str>,
    body: &str,
) -> (StatusCode, HeaderMap, String) {
    let mut builder = Request::builder()
        .method(method)
        .uri(path)
        .header(header::HOST, "localhost")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
    if let Some(origin) = origin {
        builder = builder.header(header::ORIGIN, origin);
    }
    if let Some(cookie) = cookie {
        builder = builder.header(header::COOKIE, cookie);
    }
    let request = builder
        .body(Body::from(body.to_string()))
        .expect("the request builds");
    let response = router
        .clone()
        .oneshot(request)
        .await
        .expect("the request succeeds");
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = to_bytes(response.into_body(), 64 * 1024)
        .await
        .expect("the body reads");
    (
        status,
        headers,
        String::from_utf8_lossy(&bytes).into_owned(),
    )
}

/// The token from the `rp_session` `Set-Cookie` on the response.
fn set_cookie_token(headers: &HeaderMap) -> String {
    let cookie = headers
        .get(header::SET_COOKIE)
        .expect("the cookie is set")
        .to_str()
        .expect("the cookie is text");
    let pair = cookie
        .split(';')
        .next()
        .expect("the name and value precede the attributes");
    let (_, token) = pair.split_once('=').expect("the cookie name and value");
    token.trim().to_string()
}

/// The CSRF token the web UI computes for a session token: the hex of
/// `sha256("rustpiped-csrf-v1:" + token)` (like the other web tests).
fn csrf_of(token: &str) -> String {
    let digest = auth::hash_token(&format!("rustpiped-csrf-v1:{token}"));
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        hex.push_str(&format!("{byte:02x}"));
    }
    hex
}

/// The web-UI login POST seen under `localhost`, returning the session
/// token from the cookie.
async fn ui_login(router: &Router) -> String {
    let (status, headers, _body) = send(
        router,
        "POST",
        "/ui/login",
        Some("http://localhost"),
        None,
        CORRECT_LOGIN,
    )
    .await;
    assert_eq!(status, StatusCode::SEE_OTHER, "the login redirects");
    set_cookie_token(&headers)
}

/// A registration-enabled router backed by the test database.
fn db_app(test_db: &TestDb) -> Router {
    let mut config = ServerConfig::default();
    config.accounts.registration_enabled = true;
    app_with_database(
        &config,
        StubExtractor,
        RelayConfig::default(),
        Some(test_db.db().clone()),
    )
}

/// Registers alice, signs her in through the web form and returns the
/// session cookie and CSRF token as one form-body suffix.
async fn signed_in(router: &Router) -> (String, String) {
    register(router.clone(), "alice").await;
    let token = ui_login(router).await;
    (format!("rp_session={token}"), csrf_of(&token))
}

#[tokio::test]
async fn settings_page_without_a_database_is_not_found() {
    let config = ServerConfig::default();
    let router = app_with_database(&config, StubExtractor, RelayConfig::default(), None);
    let (status, _headers, _body) = send(&router, "GET", "/ui/settings", None, None, "").await;
    assert_eq!(status, StatusCode::NOT_FOUND, "no database, no settings");
}

#[tokio::test]
#[ignore = "requires test database"]
async fn settings_page_redirects_anonymous_visitors_to_sign_in() {
    let test_db = TestDb::new().await;
    let router = db_app(&test_db);
    let (status, headers, _body) = send(&router, "GET", "/ui/settings", None, None, "").await;
    assert_eq!(status, StatusCode::SEE_OTHER, "anonymous visitors move");
    assert_eq!(
        headers.get(header::LOCATION).and_then(|v| v.to_str().ok()),
        Some("/ui/login?next=/ui/settings"),
        "to the sign-in page"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn settings_page_lists_keys_and_creates_one_shown_once() {
    let test_db = TestDb::new().await;
    let router = db_app(&test_db);
    let (cookie, csrf) = signed_in(&router).await;

    // The empty state carries the section and the create form.
    let (status, _headers, body) =
        send(&router, "GET", "/ui/settings", None, Some(&cookie), "").await;
    assert_eq!(status, StatusCode::OK, "the page renders");
    assert!(body.contains("API keys"), "the section is present");
    assert!(
        body.contains("You have no API keys yet"),
        "and starts empty"
    );
    assert!(
        body.contains("action=\"/ui/settings/api-keys\""),
        "the create form is wired"
    );

    // Create: the answer shows the full key once, with the warning.
    let form = format!("name=libretube&csrf={csrf}");
    let (status, _headers, body) = send(
        &router,
        "POST",
        "/ui/settings/api-keys",
        Some("http://localhost"),
        Some(&cookie),
        &form,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the form creates");
    assert!(
        body.contains("Key created: libretube"),
        "the answer names the key"
    );
    assert!(body.contains("shown only once"), "and warns about the key");
    let key = extract_key(&body);
    assert!(key.starts_with("rpk_"), "the shown value is the key: {key}");

    // The list now carries the key by name and prefix, never in full.
    let (status, _headers, body) =
        send(&router, "GET", "/ui/settings", None, Some(&cookie), "").await;
    assert_eq!(status, StatusCode::OK, "the page renders again");
    assert!(body.contains("libretube"), "the key is listed");
    assert!(body.contains(&key[..8]), "with its display prefix");
    assert!(!body.contains(&key), "but never the full key");

    // Revoke removes it again.
    let form = format!("key_id=1&csrf={csrf}");
    let (status, headers, _body) = send(
        &router,
        "POST",
        "/ui/settings/api-keys/revoke",
        Some("http://localhost"),
        Some(&cookie),
        &form,
    )
    .await;
    assert_eq!(status, StatusCode::SEE_OTHER, "the revocation redirects");
    assert_eq!(
        headers.get(header::LOCATION).and_then(|v| v.to_str().ok()),
        Some("/ui/settings"),
        "back to the settings page"
    );
    let (status, _headers, body) =
        send(&router, "GET", "/ui/settings", None, Some(&cookie), "").await;
    assert_eq!(status, StatusCode::OK, "the page renders");
    assert!(
        body.contains("You have no API keys yet"),
        "and is empty again"
    );

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn settings_forms_enforce_origin_and_csrf() {
    let test_db = TestDb::new().await;
    let router = db_app(&test_db);
    let (cookie, csrf) = signed_in(&router).await;
    let form = format!("name=phone&csrf={csrf}");

    // No Origin header at all.
    let (status, _headers, body) = send(
        &router,
        "POST",
        "/ui/settings/api-keys",
        None,
        Some(&cookie),
        &form,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "a form without an Origin is refused"
    );
    assert!(body.contains(CROSS_SITE), "as cross-site");

    // Cross-site Origin.
    let (status, _headers, _body) = send(
        &router,
        "POST",
        "/ui/settings/api-keys",
        Some("http://evil.example"),
        Some(&cookie),
        &form,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "a foreign Origin is refused");

    // Wrong CSRF token.
    let (status, _headers, body) = send(
        &router,
        "POST",
        "/ui/settings/api-keys",
        Some("http://localhost"),
        Some(&cookie),
        "name=phone&csrf=deadbeef",
    )
    .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "a wrong CSRF token is refused"
    );
    assert!(body.contains(INVALID_CSRF), "as invalid");

    // The revoke form checks the same way.
    let (status, _headers, _body) = send(
        &router,
        "POST",
        "/ui/settings/api-keys/revoke",
        Some("http://localhost"),
        Some(&cookie),
        "key_id=1&csrf=deadbeef",
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "also for the revoke form");

    // Nothing was created through the refused posts.
    let (status, _headers, body) =
        send(&router, "GET", "/ui/settings", None, Some(&cookie), "").await;
    assert_eq!(status, StatusCode::OK, "the page renders");
    assert!(
        body.contains("You have no API keys yet"),
        "no key slipped through"
    );

    test_db.drop_schema().await;
}

/// The API key shown on the once-answer: the `rpk_` value in the body.
fn extract_key(body: &str) -> String {
    let start = body.find("rpk_").expect("the answer shows the key");
    let head = &body[start..start + 4];
    let hex = body[start + 4..]
        .chars()
        .take_while(|c| c.is_ascii_hexdigit())
        .collect::<String>();
    format!("{head}{hex}")
}

/// The feed token in the once-shown RSS link of a settings page.
fn shown_feed_token(body: &str) -> String {
    let start = body
        .find("/feed/rss?authToken=")
        .map(|at| at + "/feed/rss?authToken=".len())
        .expect("the page shows the RSS link");
    body[start..]
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect()
}

#[tokio::test]
#[ignore = "requires test database"]
async fn settings_rss_link_carries_a_feed_token_shown_once() {
    let test_db = TestDb::new().await;
    let router = db_app(&test_db);
    let (cookie, csrf) = signed_in(&router).await;

    let (status, _headers, body) =
        send(&router, "GET", "/ui/settings", None, Some(&cookie), "").await;
    assert_eq!(status, StatusCode::OK, "the page renders");
    assert!(body.contains("id=\"feed-rss\""), "the RSS section is there");
    assert!(body.contains("Make an RSS link"), "with the make form");

    // Making one shows the link once, with a feed token in it.
    let form = format!("csrf={csrf}");
    let (status, _headers, body) = send(
        &router,
        "POST",
        "/ui/settings/feed-token",
        Some("http://localhost"),
        Some(&cookie),
        &form,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the form makes a link");
    let token = shown_feed_token(&body);
    assert!(
        token.starts_with("rft_"),
        "a feed token, not the session: {token}"
    );
    assert!(!cookie.contains(&token), "never the session token");
    let owner = test_db
        .db()
        .feed_token_user(&auth::hash_token(&token))
        .await
        .expect("lookup succeeds")
        .expect("the shown token is stored by its hash");
    assert_eq!(owner.username, "alice", "it is alice's");

    // The page afterwards says a link exists, but never shows it.
    let (status, _headers, body) =
        send(&router, "GET", "/ui/settings", None, Some(&cookie), "").await;
    assert_eq!(status, StatusCode::OK, "the page renders again");
    assert!(body.contains("You have an RSS link"), "{body}");
    assert!(!body.contains(&token), "the token is not shown again");

    // Turning it off kills the token.
    let (status, _headers, body) = send(
        &router,
        "POST",
        "/ui/settings/feed-token/remove",
        Some("http://localhost"),
        Some(&cookie),
        &form,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the form answers the page");
    assert!(body.contains("The RSS link is off."), "{body}");
    assert!(
        test_db
            .db()
            .feed_token_user(&auth::hash_token(&token))
            .await
            .expect("lookup succeeds")
            .is_none(),
        "the token is gone"
    );

    // A wrong CSRF token makes nothing.
    let (status, _headers, _body) = send(
        &router,
        "POST",
        "/ui/settings/feed-token",
        Some("http://localhost"),
        Some(&cookie),
        "csrf=deadbeef",
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "the CSRF check holds");

    test_db.drop_schema().await;
}
