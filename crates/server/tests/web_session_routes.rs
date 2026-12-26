//! Route tests for the web-UI cookie-session endpoints under `/ui` (phase 5a):
//! login, logout, session state, the CSRF and origin checks, the login
//! limiter and the security headers.

mod common;

use auth::hash_token;
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Request, StatusCode, header};
use common::accounts::{NOT_ENABLED, app, post, register, registration_app};
use db::TestDb;
use serde_json::json;
use server::server_config::ServerConfig;
use tower::ServiceExt;

const CROSS_SITE: &str = "Cross-site request rejected.";
const INVALID_CSRF: &str = "Invalid CSRF token.";
const LOGIN_LIMITED: &str = "Too many login attempts. Try again later.";
const TOO_LARGE: &str = "The request body is too large.";
const CORRECT_LOGIN: &str = "username=alice&password=correct+horse+battery";
const WRONG_LOGIN: &str = "username=alice&password=wrong+horse+battery";
const CSP: &str = "default-src 'self'; img-src 'self' data:; \
                   media-src 'self' blob: https:; frame-ancestors 'none'; \
                   base-uri 'none'; form-action 'self'";

/// Sends the request to the router with a `Host: localhost` header, the
/// given `Origin` (when not `None`) and `rp_session` cookie (when not
/// `None`), and returns the status, the response headers and the body text.
async fn send(
    router: Router,
    method: &str,
    path: &str,
    origin: Option<&str>,
    cookie: Option<&str>,
    body: &str,
) -> (StatusCode, HeaderMap, String) {
    let mut builder = Request::builder()
        .method(method)
        .uri(path)
        .header(header::HOST, "localhost");
    if let Some(origin) = origin {
        builder = builder.header(header::ORIGIN, origin);
    }
    if let Some(cookie) = cookie {
        builder = builder.header(header::COOKIE, cookie);
    }
    let request = builder
        .body(if body.is_empty() {
            Body::empty()
        } else {
            Body::from(body.to_string())
        })
        .expect("the request builds");
    let response = router.oneshot(request).await.expect("the request succeeds");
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

/// The `Location` header of a response, if any.
fn location(headers: &HeaderMap) -> Option<String> {
    headers
        .get(header::LOCATION)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string)
}

/// The CSRF token the web UI computes for a session token: the hex of
/// `sha256("rustpiped-csrf-v1:" + token)`.
fn csrf_of(token: &str) -> String {
    let digest = hash_token(&format!("rustpiped-csrf-v1:{token}"));
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        hex.push_str(&format!("{byte:02x}"));
    }
    hex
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
    let (_, token) = pair
        .split_once('=')
        .expect("the token follows the cookie name");
    token.trim().to_string()
}

/// A login POST seen under `localhost`, returning the new session token.
async fn ui_login_token(router: &Router, body: &str) -> (HeaderMap, String) {
    let (status, headers, _body) = send(
        router.clone(),
        "POST",
        "/ui/login",
        Some("http://localhost"),
        None,
        body,
    )
    .await;
    assert_eq!(status, StatusCode::SEE_OTHER, "the login redirects");
    let token = set_cookie_token(&headers);
    (headers, token)
}

/// Registers `alice` on a router with a test database and returns it.
async fn logged_in_app() -> (TestDb, Router) {
    let test_db = TestDb::new().await;
    register(registration_app(&test_db), "alice").await;
    let db = test_db.db().clone();
    (test_db, app(&ServerConfig::default(), Some(db)))
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ui_login_sets_cookie_and_redirects() {
    let (test_db, router) = logged_in_app().await;
    let (headers, token) = ui_login_token(&router, CORRECT_LOGIN).await;
    assert_eq!(
        location(&headers).as_deref(),
        Some("/ui/"),
        "without a next the login goes to /ui/"
    );
    assert_eq!(token.len(), 64, "the token is 64 hex characters");
    let cookie = headers
        .get(header::SET_COOKIE)
        .expect("the cookie is set")
        .to_str()
        .expect("the cookie is text");
    assert!(
        cookie.starts_with(&format!(
            "rp_session={token}; HttpOnly; SameSite=Lax; Path=/; Max-Age="
        )),
        "the cookie carries the expected attributes: {cookie}"
    );
    assert!(
        !cookie.contains("Secure"),
        "no Secure without a trusted https proxy"
    );
    assert_legacy_cookie_expired(&headers);
    test_db.drop_schema().await;
}

/// The response also expires the session cookie of the old `Path=/ui`
/// scope (a browser holding both would send two to `/ui`).
fn assert_legacy_cookie_expired(headers: &axum::http::HeaderMap) {
    let all: Vec<&str> = headers
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .collect();
    assert!(
        all.contains(&"rp_session=; HttpOnly; SameSite=Lax; Path=/ui; Max-Age=0"),
        "the old /ui cookie is expired: {all:?}"
    );
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ui_login_wrong_password_redirects_without_cookie() {
    let (test_db, router) = logged_in_app().await;
    let (status, headers, _body) = send(
        router,
        "POST",
        "/ui/login",
        Some("http://localhost"),
        None,
        WRONG_LOGIN,
    )
    .await;
    assert_eq!(status, StatusCode::SEE_OTHER, "a wrong login redirects");
    assert_eq!(
        location(&headers).as_deref(),
        Some("/ui/login?error=invalid"),
        "the redirect carries the error flag"
    );
    assert!(
        headers.get(header::SET_COOKIE).is_none(),
        "no cookie is set"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ui_login_uses_same_limiter_and_returns_429() {
    let (test_db, router) = logged_in_app().await;
    for attempt in 1..=10 {
        let (status, headers, _body) = send(
            router.clone(),
            "POST",
            "/ui/login",
            Some("http://localhost"),
            None,
            WRONG_LOGIN,
        )
        .await;
        assert_eq!(status, StatusCode::SEE_OTHER, "failure {attempt} redirects");
        assert_eq!(
            location(&headers).as_deref(),
            Some("/ui/login?error=invalid"),
            "failure {attempt} keeps the redirect"
        );
    }
    let (status, headers, body) = send(
        router.clone(),
        "POST",
        "/ui/login",
        Some("http://localhost"),
        None,
        WRONG_LOGIN,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::TOO_MANY_REQUESTS,
        "the eleventh attempt is limited"
    );
    let retry_after = headers
        .get(header::RETRY_AFTER)
        .expect("the Retry-After header is present")
        .to_str()
        .expect("the header is text")
        .parse::<u64>()
        .expect("the header is a number");
    assert!(retry_after >= 1, "the retry time is at least one second");
    assert_eq!(body, LOGIN_LIMITED, "the body carries the limit text");
    assert_eq!(
        headers
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok()),
        Some("text/plain"),
        "the limit answer is plain text"
    );
    let correct = json!({"username": "alice", "password": "correct horse battery"}).to_string();
    let (status, _value) = post(router, "/login", &correct, None).await;
    assert_eq!(
        status,
        StatusCode::TOO_MANY_REQUESTS,
        "the JSON /login shares the limiter of /ui/login"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ui_login_rejects_missing_origin() {
    let (test_db, router) = logged_in_app().await;
    let (status, _headers, body) =
        send(router, "POST", "/ui/login", None, None, CORRECT_LOGIN).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "the origin is checked first");
    assert_eq!(body, CROSS_SITE, "the cross-site text is returned");
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ui_login_rejects_cross_origin() {
    let (test_db, router) = logged_in_app().await;
    let (status, _headers, body) = send(
        router,
        "POST",
        "/ui/login",
        Some("http://evil.example"),
        None,
        CORRECT_LOGIN,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "a foreign origin is refused");
    assert_eq!(body, CROSS_SITE, "the cross-site text is returned");
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ui_login_rejects_oversized_body() {
    let (test_db, router) = logged_in_app().await;
    let big = format!("username=alice&password={}", "a".repeat(4090));
    assert!(big.len() > 4096, "the test body is over the limit");
    let (status, _headers, body) = send(
        router,
        "POST",
        "/ui/login",
        Some("http://localhost"),
        None,
        &big,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::PAYLOAD_TOO_LARGE,
        "an over-limit body is a 413"
    );
    assert_eq!(body, TOO_LARGE, "the too-large text is returned");
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ui_login_sanitizes_next() {
    let (test_db, router) = logged_in_app().await;
    let (status, headers, _body) = send(
        router.clone(),
        "POST",
        "/ui/login",
        Some("http://localhost"),
        None,
        &format!("{CORRECT_LOGIN}&next=/ui/profile"),
    )
    .await;
    assert_eq!(status, StatusCode::SEE_OTHER, "the login succeeds");
    assert_eq!(
        location(&headers).as_deref(),
        Some("/ui/profile"),
        "a safe next is kept"
    );
    let (status, headers, _body) = send(
        router,
        "POST",
        "/ui/login",
        Some("http://localhost"),
        None,
        &format!("{CORRECT_LOGIN}&next=http://evil.example"),
    )
    .await;
    assert_eq!(status, StatusCode::SEE_OTHER, "the login succeeds");
    assert_eq!(
        location(&headers).as_deref(),
        Some("/ui/"),
        "a foreign next falls back to /ui/"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ui_session_returns_username_and_csrf() {
    let (test_db, router) = logged_in_app().await;
    let (_headers, token) = ui_login_token(&router, CORRECT_LOGIN).await;
    let (status, _headers, body) = send(
        router,
        "GET",
        "/ui/session",
        None,
        Some(&format!("rp_session={token}")),
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the session is found");
    let value: serde_json::Value = serde_json::from_str(&body).expect("the body is JSON");
    assert_eq!(value["username"], "alice", "the username is returned");
    assert_eq!(
        value["csrf"],
        csrf_of(&token),
        "the CSRF token is derived from the session token"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ui_session_without_cookie_is_401() {
    let (test_db, router) = logged_in_app().await;
    let (status, _headers, body) = send(router, "GET", "/ui/session", None, None, "").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "no cookie is a 401");
    let value: serde_json::Value = serde_json::from_str(&body).expect("the body is JSON");
    assert_eq!(value["error"], "unauthorized", "the error field is fixed");
    assert_eq!(
        value["message"], "Not signed in.",
        "the message is the sign-in text"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ui_logout_requires_csrf() {
    let (test_db, router) = logged_in_app().await;
    let (_headers, token) = ui_login_token(&router, CORRECT_LOGIN).await;
    let cookie = format!("rp_session={token}");
    let (status, _headers, body) = send(
        router.clone(),
        "POST",
        "/ui/logout",
        Some("http://localhost"),
        Some(&cookie),
        "csrf=not-the-csrf",
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "a wrong CSRF token is a 403");
    assert_eq!(body, INVALID_CSRF, "the CSRF text is returned");
    let (status, _headers, body) = send(
        router.clone(),
        "POST",
        "/ui/logout",
        Some("http://localhost"),
        Some(&cookie),
        "",
    )
    .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "a missing CSRF token is a 403"
    );
    assert_eq!(body, INVALID_CSRF, "the CSRF text is returned");
    let (status, _headers, _body) =
        send(router, "GET", "/ui/session", None, Some(&cookie), "").await;
    assert_eq!(
        status,
        StatusCode::OK,
        "the failed logouts kept the session"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ui_logout_deletes_only_that_session() {
    let (test_db, router) = logged_in_app().await;
    let (_headers, token) = ui_login_token(&router, CORRECT_LOGIN).await;
    let correct = json!({"username": "alice", "password": "correct horse battery"}).to_string();
    let (status, value) = post(router.clone(), "/login", &correct, None).await;
    assert_eq!(status, StatusCode::OK, "the sibling login succeeds");
    let sibling = value["token"]
        .as_str()
        .expect("a token is returned")
        .to_string();
    let cookie = format!("rp_session={token}");
    let csrf = csrf_of(&token);
    let (status, headers, _body) = send(
        router.clone(),
        "POST",
        "/ui/logout",
        Some("http://localhost"),
        Some(&cookie),
        &format!("csrf={csrf}"),
    )
    .await;
    assert_eq!(status, StatusCode::SEE_OTHER, "the logout redirects");
    assert_eq!(
        location(&headers).as_deref(),
        Some("/ui/login"),
        "the redirect goes back to the login"
    );
    let cleared = headers
        .get(header::SET_COOKIE)
        .expect("the cookie is cleared")
        .to_str()
        .expect("the cookie is text");
    assert!(
        cleared.starts_with("rp_session=; HttpOnly; SameSite=Lax; Path=/; Max-Age=0"),
        "the cookie is cleared: {cleared}"
    );
    assert_legacy_cookie_expired(&headers);
    let (status, _headers, _body) = send(
        router.clone(),
        "GET",
        "/ui/session",
        None,
        Some(&cookie),
        "",
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "the logged-out session is gone"
    );
    let (status, _headers, _body) = send(
        router.clone(),
        "GET",
        "/ui/session",
        None,
        Some(&format!("rp_session={sibling}")),
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the sibling session survives");
    let (status, headers, _body) = send(
        router,
        "POST",
        "/ui/logout",
        Some("http://localhost"),
        None,
        "",
    )
    .await;
    assert_eq!(
        status,
        StatusCode::SEE_OTHER,
        "a logout without a session still redirects"
    );
    assert_eq!(
        location(&headers).as_deref(),
        Some("/ui/login"),
        "the idempotent logout goes to the login"
    );
    assert!(
        headers.get(header::SET_COOKIE).is_none(),
        "no cookie is cleared without a session"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ui_responses_have_security_headers() {
    let (test_db, router) = logged_in_app().await;
    let (status, headers, _body) = send(
        router.clone(),
        "POST",
        "/ui/login",
        Some("http://localhost"),
        None,
        CORRECT_LOGIN,
    )
    .await;
    assert_eq!(status, StatusCode::SEE_OTHER, "the login redirects");
    assert_security_headers(&headers);
    let (_status, headers, _body) = send(
        router,
        "POST",
        "/ui/login",
        Some("http://evil.example"),
        None,
        CORRECT_LOGIN,
    )
    .await;
    assert_security_headers(&headers);
    test_db.drop_schema().await;
}

/// Asserts the web-UI security headers on a response.
fn assert_security_headers(headers: &HeaderMap) {
    assert_eq!(
        headers
            .get(header::CONTENT_SECURITY_POLICY)
            .and_then(|v| v.to_str().ok()),
        Some(CSP),
        "the CSP is set"
    );
    assert_eq!(
        headers
            .get(header::X_CONTENT_TYPE_OPTIONS)
            .and_then(|v| v.to_str().ok()),
        Some("nosniff"),
        "nosniff is set"
    );
    assert_eq!(
        headers
            .get(header::X_FRAME_OPTIONS)
            .and_then(|v| v.to_str().ok()),
        Some("DENY"),
        "the frame option is DENY"
    );
    assert_eq!(
        headers
            .get(header::REFERRER_POLICY)
            .and_then(|v| v.to_str().ok()),
        Some("same-origin"),
        "the referrer policy is same-origin"
    );
    assert_eq!(
        headers
            .get(header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok()),
        Some("no-store"),
        "the responses are not cached"
    );
}

#[tokio::test]
#[ignore = "requires test database"]
async fn api_routes_ignore_cookie() {
    let (test_db, router) = logged_in_app().await;
    let (_headers, token) = ui_login_token(&router, CORRECT_LOGIN).await;
    let cookie = format!("rp_session={token}");
    let (status, _headers, _body) = send(
        router.clone(),
        "GET",
        "/subscribed",
        None,
        Some(&cookie),
        "",
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "the API still wants the token header"
    );
    let (status, _headers, _body) = send(
        router,
        "GET",
        "/x/export/subscriptions",
        None,
        Some(&cookie),
        "",
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "the API still wants the token header"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
async fn ui_routes_without_database_return_the_accounts_disabled_404() {
    let router = app(&ServerConfig::default(), None);
    for (method, path) in [
        ("POST", "/ui/login"),
        ("POST", "/ui/logout"),
        ("GET", "/ui/session"),
    ] {
        let (status, headers, body) = send(router.clone(), method, path, None, None, "").await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{method} {path} is a 404");
        let value: serde_json::Value = serde_json::from_str(&body).expect("the body is JSON");
        assert_eq!(
            value["error"], NOT_ENABLED,
            "the error field carries the text"
        );
        assert_eq!(
            value["message"], NOT_ENABLED,
            "the message field carries the text"
        );
        assert_eq!(
            headers
                .get(header::CONTENT_SECURITY_POLICY)
                .and_then(|v| v.to_str().ok()),
            Some(CSP),
            "the 404 carries the security headers too"
        );
    }
}

/// Every `Set-Cookie` of a response.
fn set_cookies(headers: &HeaderMap) -> Vec<String> {
    headers
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .map(str::to_owned)
        .collect()
}

/// fix-old-cookie: a browser that signed in before fix-kept-web holds a
/// `Path=/ui` cookie the player's own requests never carry. A signed-in
/// page re-issues it at `Path=/` with the session's remaining lifetime
/// and expires the `/ui` copy.
#[tokio::test]
#[ignore = "requires test database"]
async fn a_signed_in_page_moves_the_cookie_to_the_whole_site() {
    let (test_db, router) = logged_in_app().await;
    let (_, token) = ui_login_token(&router, CORRECT_LOGIN).await;
    let cookie = format!("rp_session={token}");
    let (status, headers, _) = send(
        router.clone(),
        "GET",
        "/ui/settings",
        None,
        Some(&cookie),
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the settings page renders");
    let all = set_cookies(&headers);
    let moved = all
        .iter()
        .find(|c| {
            c.starts_with(&format!(
                "rp_session={token}; HttpOnly; SameSite=Lax; Path=/; Max-Age="
            ))
        })
        .unwrap_or_else(|| panic!("the cookie is re-issued at Path=/: {all:?}"));
    let max_age: i64 = moved
        .rsplit("Max-Age=")
        .next()
        .and_then(|rest| rest.split(';').next())
        .and_then(|age| age.parse().ok())
        .expect("a Max-Age");
    assert!(
        max_age > 0 && max_age <= 86_400 * 90,
        "the session's remaining life: {max_age}"
    );
    assert_legacy_cookie_expired(&headers);

    // A static asset (publicly cacheable) gets no cookie.
    let (_, headers, _) = send(
        router.clone(),
        "GET",
        "/ui/static/app.css",
        None,
        Some(&cookie),
        "",
    )
    .await;
    assert!(set_cookies(&headers).is_empty(), "no cookie on an asset");

    // A token the database does not know is not re-issued.
    let stale = format!("rp_session={}", "a".repeat(token.len()));
    let (_, headers, _) = send(
        router.clone(),
        "GET",
        "/ui/settings",
        None,
        Some(&stale),
        "",
    )
    .await;
    assert!(
        set_cookies(&headers).is_empty(),
        "no cookie for an unknown token"
    );
    test_db.drop_schema().await;
}

/// A browser holding both cookies sends two to `/ui` (rejected as signed
/// out): the response expires the old `/ui` one, so the next page works.
#[tokio::test]
#[ignore = "requires test database"]
async fn two_session_cookies_get_the_old_one_expired() {
    let (test_db, router) = logged_in_app().await;
    let (_, token) = ui_login_token(&router, CORRECT_LOGIN).await;
    let both = format!("rp_session={token}; rp_session={token}");
    let (_, headers, _) = send(router.clone(), "GET", "/ui/login", None, Some(&both), "").await;
    assert_legacy_cookie_expired(&headers);
    test_db.drop_schema().await;
}
