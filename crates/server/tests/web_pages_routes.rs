//! Route tests for the web-UI pages under `/ui` (phase 5b): the home page,
//! the sign-in page, and the embedded stylesheet.

mod common;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Request, StatusCode, header};
use common::accounts::{NOT_ENABLED, app, register, registration_app};
use db::TestDb;
use db::TwitchLiveStatus;
use server::server_config::ServerConfig;
use tower::ServiceExt;
use web::{css_hash, ui_hash};

const CSP: &str = "default-src 'self'; img-src 'self' data: https:; \
                   media-src 'self' blob: https:; frame-ancestors 'none'; \
                   base-uri 'none'; form-action 'self'";
const CORRECT_LOGIN: &str = "username=alice&password=correct+horse+battery";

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

/// Registers `alice` on a test database and returns the database and the
/// router of the server with it.
async fn accounted_app() -> (TestDb, Router) {
    let test_db = TestDb::new().await;
    register(registration_app(&test_db), "alice").await;
    let db = test_db.db().clone();
    (test_db, app(&ServerConfig::default(), Some(db)))
}

/// Logs in through the 5a form login and returns the new session token.
async fn ui_login_token(router: &Router, body: &str) -> String {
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
    set_cookie_token(&headers)
}

#[tokio::test]
async fn ui_home_without_database_returns_accounts_disabled_404() {
    let router = app(&ServerConfig::default(), None);
    let (status, headers, body) = send(router, "GET", "/ui/", None, None, "").await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "home is a 404 without accounts"
    );
    assert_eq!(
        headers
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok()),
        Some("text/html; charset=utf-8"),
        "the no-database page is HTML, not JSON"
    );
    assert!(
        body.contains(NOT_ENABLED),
        "the body carries the accounts-disabled message: {body}"
    );
}

#[tokio::test]
async fn ui_no_database_pages_share_one_body() {
    let routes = [
        ("GET", "/ui/"),
        ("GET", "/ui/login"),
        ("GET", "/ui/feed"),
        ("GET", "/ui/feed/more"),
        ("GET", "/ui/subscriptions"),
        ("GET", "/ui/subscriptions/export?format=piped"),
        ("POST", "/ui/subscribe"),
        ("POST", "/ui/unsubscribe"),
    ];
    let mut first: Option<(StatusCode, String, String)> = None;
    for (method, path) in routes {
        let (status, headers, body) = send(
            app(&ServerConfig::default(), None),
            method,
            path,
            None,
            None,
            "",
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{method} {path} is a 404");
        let content_type = headers
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .expect("a content type");
        match first.as_mut() {
            Some(first) => {
                assert_eq!(status, first.0, "{method} {path} matches the first status");
                assert_eq!(body, first.1, "{method} {path} shares the body");
                assert_eq!(
                    content_type, first.2,
                    "{method} {path} shares the content type"
                );
            }
            None => {
                first = Some((status, body, content_type.to_string()));
            }
        }
    }
}

#[tokio::test]
async fn static_css_works_without_database() {
    let router = app(&ServerConfig::default(), None);
    let (status, headers, body) = send(router, "GET", "/ui/static/app.css", None, None, "").await;
    assert_eq!(status, StatusCode::OK, "the stylesheet is served");
    assert_eq!(
        headers
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok()),
        Some("text/css; charset=utf-8"),
        "the content type is CSS"
    );
    assert!(
        body.contains(":root") && body.contains("color-scheme"),
        "the body is the embedded stylesheet"
    );
}

#[tokio::test]
async fn static_css_with_matching_hash_is_immutable() {
    let router = app(&ServerConfig::default(), None);
    let path = format!("/ui/static/app.css?v={}", css_hash());
    let (status, headers, _body) = send(router, "GET", &path, None, None, "").await;
    assert_eq!(status, StatusCode::OK, "the stylesheet is served");
    assert_eq!(
        headers
            .get(header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok()),
        Some("public, max-age=31536000, immutable"),
        "a matching version is immutable"
    );
}

#[tokio::test]
async fn static_css_without_hash_is_no_cache() {
    let router = app(&ServerConfig::default(), None);
    let (status, headers, _body) =
        send(router.clone(), "GET", "/ui/static/app.css", None, None, "").await;
    assert_eq!(status, StatusCode::OK, "the stylesheet is served");
    assert_eq!(
        headers
            .get(header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok()),
        Some("no-cache"),
        "no version is no-cache"
    );
    let (status, headers, _body) = send(
        router,
        "GET",
        "/ui/static/app.css?v=0000000000000000",
        None,
        None,
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the stylesheet is served");
    assert_eq!(
        headers
            .get(header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok()),
        Some("no-cache"),
        "a wrong version is no-cache"
    );
}

#[tokio::test]
async fn static_unknown_asset_is_404() {
    let router = app(&ServerConfig::default(), None);
    let (status, _headers, _body) =
        send(router, "GET", "/ui/static/other.css", None, None, "").await;
    assert_eq!(status, StatusCode::NOT_FOUND, "an unknown asset is a 404");
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ui_home_redirects_to_login_when_signed_out() {
    let (test_db, router) = accounted_app().await;
    let (status, headers, _body) = send(router, "GET", "/ui/", None, None, "").await;
    assert_eq!(
        status,
        StatusCode::SEE_OTHER,
        "an unsigned-in home redirects"
    );
    assert_eq!(
        location(&headers).as_deref(),
        Some("/ui/login"),
        "the redirect goes to the sign-in page"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ui_login_page_renders_form_with_sanitized_next() {
    let (test_db, router) = accounted_app().await;
    let (status, _headers, body) = send(
        router.clone(),
        "GET",
        "/ui/login?next=/ui/profile",
        None,
        None,
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the sign-in page renders");
    assert!(
        body.contains(r#"action="/ui/login""#),
        "the form posts to /ui/login: {body}"
    );
    assert!(
        body.contains(r#"hx-boost="false""#),
        "the login form posts without boosted navigation: {body}"
    );
    assert!(
        body.contains(&format!(
            r#"<script src="/ui/static/ui.js?v={}" defer>"#,
            ui_hash()
        )),
        "the loader script tag: {body}"
    );
    assert!(
        body.contains(r#"body hx-boost="true""#),
        "the body enables htmx boosted navigation: {body}"
    );
    assert!(
        body.contains(r#"name="username""#),
        "the form has the username field"
    );
    assert!(
        body.contains(r#"name="password""#),
        "the form has the password field"
    );
    assert!(
        body.contains(r#"name="next" value="/ui/profile""#),
        "a safe next is kept as a hidden field: {body}"
    );
    let (status, _headers, body) = send(
        router,
        "GET",
        "/ui/login?next=http://evil.example",
        None,
        None,
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the sign-in page renders");
    assert!(
        !body.contains(r#"name="next""#),
        "an unsafe next is dropped: {body}"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ui_login_page_shows_error_on_invalid() {
    let (test_db, router) = accounted_app().await;
    let (status, _headers, body) = send(
        router.clone(),
        "GET",
        "/ui/login?error=invalid",
        None,
        None,
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the sign-in page renders");
    assert!(
        body.contains("Wrong username or password."),
        "the failed login message is shown: {body}"
    );
    let (status, _headers, body) = send(router, "GET", "/ui/login", None, None, "").await;
    assert_eq!(status, StatusCode::OK, "the sign-in page renders");
    assert!(
        !body.contains("Wrong username or password."),
        "the message is only shown with the error flag"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ui_home_shows_username_and_logout_form_with_csrf() {
    let (test_db, router) = accounted_app().await;
    let token = ui_login_token(&router, CORRECT_LOGIN).await;
    let cookie = format!("rp_session={token}");
    let (status, _headers, body) = send(router, "GET", "/ui/", None, Some(&cookie), "").await;
    assert_eq!(status, StatusCode::OK, "the home page renders");
    assert!(
        body.contains("alice"),
        "the header shows the username: {body}"
    );
    assert!(
        body.contains(r#"action="/ui/logout""#),
        "the logout form posts to /ui/logout: {body}"
    );
    assert!(
        body.contains(r#"name="csrf""#),
        "the logout form carries the hidden CSRF token: {body}"
    );
    assert!(
        body.contains(r#"hx-boost="false""#),
        "the logout form posts without boosted navigation: {body}"
    );
    assert!(
        body.contains(&format!(
            r#"<script src="/ui/static/ui.js?v={}" defer>"#,
            ui_hash()
        )),
        "the loader script tag: {body}"
    );
    assert!(
        body.contains(r#"body hx-boost="true""#),
        "the body enables htmx boosted navigation: {body}"
    );
    assert!(
        body.contains("Your feed will appear here."),
        "the placeholder feed line is shown"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ui_search_page_loads_ui_js_and_boots_body() {
    let (test_db, router) = accounted_app().await;
    let (status, _headers, body) = send(router, "GET", "/ui/search?q=test", None, None, "").await;
    assert_eq!(status, StatusCode::OK, "the search page renders");
    assert!(
        body.contains(&format!(
            r#"<script src="/ui/static/ui.js?v={}" defer>"#,
            ui_hash()
        )),
        "the search page loads the versioned ui.js script: {body}"
    );
    assert!(
        body.contains(r#"body hx-boost="true""#),
        "the search page body enables boosted navigation: {body}"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ui_login_page_redirects_home_when_signed_in() {
    let (test_db, router) = accounted_app().await;
    let token = ui_login_token(&router, CORRECT_LOGIN).await;
    let cookie = format!("rp_session={token}");
    let (status, headers, _body) = send(router, "GET", "/ui/login", None, Some(&cookie), "").await;
    assert_eq!(
        status,
        StatusCode::SEE_OTHER,
        "a signed-in visit to the sign-in page redirects"
    );
    assert_eq!(
        location(&headers).as_deref(),
        Some("/ui/"),
        "the redirect goes to the home page"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ui_pages_carry_security_headers_and_no_store() {
    let (test_db, router) = accounted_app().await;
    let token = ui_login_token(&router, CORRECT_LOGIN).await;
    let cookie = format!("rp_session={token}");
    let (_status, headers, _body) = send(router.clone(), "GET", "/ui/login", None, None, "").await;
    assert_security_headers(&headers);
    let (_status, headers, _body) =
        send(router.clone(), "GET", "/ui/", None, Some(&cookie), "").await;
    assert_security_headers(&headers);
    let (_status, headers, _body) = send(router, "GET", "/ui/static/app.css", None, None, "").await;
    assert_eq!(
        headers
            .get(header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok()),
        Some("no-cache"),
        "the stylesheet keeps its own no-cache value"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn every_ui_page_has_mini_player_container() {
    let (test_db, router) = accounted_app().await;
    let token = ui_login_token(&router, CORRECT_LOGIN).await;
    let cookie = format!("rp_session={token}");
    // /ui/login redirects signed-in users home, so the sign-in form (and its
    // mini-player container) is rendered only while signed out.
    let (_status, _headers, body) = send(router.clone(), "GET", "/ui/login", None, None, "").await;
    assert!(
        body.contains(
            r#"<div id="mini-player" class="mini-player" hx-preserve="true" hidden></div>"#
        ),
        "/ui/login keeps the preserved mini-player container"
    );
    for path in [
        "/ui/",
        "/ui/search?q=test",
        "/ui/channel/UCaaaaaaaaaaaaaaaaaaaaaa",
        "/ui/playlist/PLaaaaaaaaaaaaaaaaaaaa",
        "/ui/watch?v=dQw4w9WgXcQ",
    ] {
        let (_status, _headers, body) =
            send(router.clone(), "GET", path, None, Some(&cookie), "").await;
        assert!(
            body.contains(
                r#"<div id="mini-player" class="mini-player" hx-preserve="true" hidden></div>"#
            ),
            "{path} keeps the preserved mini-player container"
        );
    }
    test_db.drop_schema().await;
}

// --- the Twitch watch page (`/ui/tw/{login}`) -------------------------------

#[tokio::test]
async fn ui_twitch_watch_rejects_an_unrouteable_login() {
    let router = app(&ServerConfig::default(), None);
    let (status, _headers, body) =
        send(router, "GET", "/ui/tw/not%20a%20login", None, None, "").await;
    assert_eq!(status, StatusCode::NOT_FOUND, "a bad login is a 404");
    assert!(
        body.contains("That is not a Twitch channel login."),
        "the page says why: {body}"
    );
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ui_twitch_watch_of_a_channel_never_seen_live_is_offline() {
    let (test_db, router) = accounted_app().await;
    let token = ui_login_token(&router, CORRECT_LOGIN).await;
    let cookie = format!("rp_session={token}");
    let (status, _headers, body) =
        send(router, "GET", "/ui/tw/neverlive", None, Some(&cookie), "").await;
    assert_eq!(status, StatusCode::OK, "an offline channel is a page");
    assert!(
        body.contains("not live"),
        "the page says the channel is offline: {body}"
    );
    assert!(
        !body.contains(r#"id="player-slot""#),
        "an offline channel gets no player: {body}"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ui_twitch_watch_page_shows_the_live_channel_and_the_player_slot() {
    let (test_db, router) = accounted_app().await;
    let token = ui_login_token(&router, CORRECT_LOGIN).await;
    let cookie = format!("rp_session={token}");
    let db = test_db.db();
    let user = db
        .user_by_username("alice")
        .await
        .expect("the lookup works")
        .expect("alice is registered");
    db.subscribe_twitch(user.id, "4242424242", "On Air", "onair")
        .await
        .expect("the follow inserts");
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock after the epoch")
        .as_millis()
        .try_into()
        .expect("clock in i64 range");
    let mut fallback = std::collections::HashMap::new();
    fallback.insert("4242424242".to_string(), "onair".to_string());
    let mut tx = db.pool().begin().await.expect("the tx begins");
    db::twitch_apply_round(
        &mut tx,
        &[TwitchLiveStatus {
            channel_id: "4242424242".to_string(),
            live: true,
            title: Some("Building a parser".to_string()),
            viewers: Some(1234),
            started_ms: Some(now_ms - 60_000),
            ..Default::default()
        }],
        &fallback,
        now_ms,
    )
    .await
    .expect("the round applies");
    tx.commit().await.expect("the round commits");

    let (status, _headers, body) =
        send(router, "GET", "/ui/tw/onair", None, Some(&cookie), "").await;
    assert_eq!(status, StatusCode::OK, "the live page renders");
    assert!(
        body.contains(r#"class="badge badge-live""#) && body.contains(">LIVE<"),
        "the page carries the LIVE badge: {body}"
    );
    assert!(body.contains("On Air"), "the channel name is shown: {body}");
    assert!(
        body.contains("Building a parser"),
        "the stream title is shown: {body}"
    );
    assert!(
        body.contains("viewers"),
        "the viewer count is shown: {body}"
    );
    assert!(
        body.contains(r#"id="player-slot""#)
            && body.contains(r#"data-player-src="/ui/static/twitch.js?v="#),
        "the slot names the player island to load: {body}"
    );
    assert!(
        body.contains(r#"data-twitch-login="onair""#),
        "the slot carries the login: {body}"
    );
    test_db.drop_schema().await;
}
