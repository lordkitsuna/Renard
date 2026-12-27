//! Route tests for the server-rendered subscription page under
//! `/ui/subscriptions` and the subscribe and unsubscribe form posts of phase
//! 5e-2. The no-database responses need no test database; the signed-in
//! responses use it and are marked ignored.

mod common;

use auth::hash_token;
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Request, StatusCode, header};
use db::TestDb;
use extractor::{ExtractError, Extractor};
use model::channel::{Channel, ChannelTabPage, StreamsPage};
use model::comments::CommentsPage;
use model::music_search::MusicSearchKind;
use model::playlist::Playlist;
use model::search::{SearchFilter, SearchResult};
use model::streams::Streams;
use model::video_id::VideoId;
use relay::RelayConfig;
use serde_json::json;
use server::app::app_with_database;
use server::server_config::ServerConfig;
use tower::ServiceExt;

use common::accounts::{NOT_ENABLED, app, post, register, registration_app};

const CHANNEL_A: &str = "UC01234567890123456789AB";
const CHANNEL_B: &str = "UC5432109876543210AB12CD";
const CROSS_SITE: &str = "Cross-site request rejected.";
const INVALID_CSRF: &str = "Invalid CSRF token.";
const INVALID_REQUEST: &str = "Invalid request sent.";
const CORRECT_LOGIN: &str = "username=alice&password=correct+horse+battery";
const CSP: &str = "default-src 'self'; img-src 'self' data:; \
                    media-src 'self' blob: https:; frame-ancestors 'none'; \
                    base-uri 'none'; form-action 'self'";

/// An extractor that returns a minimal channel for `CHANNEL_A` and
/// `NotFound` for everything else, so the channel page tests need no
/// network and no data directory.
struct ChannelStubExtractor;

impl Extractor for ChannelStubExtractor {
    async fn streams(&self, _video_id: &VideoId) -> Result<Streams, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn comments(&self, _video_id: &VideoId) -> Result<CommentsPage, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn comments_next(
        &self,
        _video_id: &VideoId,
        _nextpage: &str,
    ) -> Result<CommentsPage, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn search(
        &self,
        _query: &str,
        _filter: SearchFilter,
    ) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn search_next(&self, _token: &str) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::BadNextPage)
    }

    async fn music_search(
        &self,
        _query: &str,
        _kind: MusicSearchKind,
    ) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn music_search_next(&self, _token: &str) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::BadNextPage)
    }

    async fn suggestions(&self, _query: &str) -> Result<Vec<String>, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn channel(&self, id: &str) -> Result<Channel, ExtractError> {
        if id == CHANNEL_A {
            return Ok(Channel {
                name: Some("Channel A".to_string()),
                ..Default::default()
            });
        }
        Err(ExtractError::NotFound)
    }

    async fn channel_by_name(&self, _name: &str) -> Result<Channel, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn channel_next(&self, _id: &str, _nextpage: &str) -> Result<StreamsPage, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn channel_tab(
        &self,
        _data: &str,
        _nextpage: Option<&str>,
    ) -> Result<ChannelTabPage, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn playlist(&self, _id: &str) -> Result<Playlist, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn playlist_next(&self, _id: &str, _nextpage: &str) -> Result<StreamsPage, ExtractError> {
        Err(ExtractError::NotFound)
    }
}

/// Sends a form-encoded request to the router with the given `Origin` and
/// `rp_session` cookie (when not `None`) and returns the status, the
/// response headers and the body text.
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
        .body(Body::from(body.to_string()))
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

/// The web-UI login POST seen under `localhost`, returning the new session
/// token.
async fn ui_login(router: Router) -> String {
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
        ChannelStubExtractor,
        RelayConfig::default(),
        Some(test_db.db().clone()),
    )
}

/// The security headers of every page: the CSP, nosniff, frame, referrer
/// and cache settings.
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
async fn subscriptions_without_database_is_404() {
    let (status, _headers, body) = send(
        app(&ServerConfig::default(), None),
        "GET",
        "/ui/subscriptions",
        None,
        None,
        "",
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "no database means accounts are disabled"
    );
    assert!(
        body.contains(NOT_ENABLED),
        "the body carries the accounts-disabled message: {body}"
    );
}

#[tokio::test]
async fn subscribe_without_database_is_404() {
    let (status, _headers, body) = send(
        app(&ServerConfig::default(), None),
        "POST",
        "/ui/subscribe",
        Some("http://localhost"),
        None,
        &format!("channel_id={CHANNEL_A}"),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "the database check precedes everything else"
    );
    assert!(
        body.contains(NOT_ENABLED),
        "the body carries the accounts-disabled message: {body}"
    );
}

#[tokio::test]
async fn channel_page_without_database_has_empty_actions() {
    let router = app_with_database(
        &ServerConfig::default(),
        ChannelStubExtractor,
        RelayConfig::default(),
        None,
    );
    let path = format!("/ui/channel/{CHANNEL_A}");
    let (status, _headers, body) = send(router, "GET", &path, None, None, "").await;
    assert_eq!(status, StatusCode::OK, "the channel page renders: {body}");
    assert!(body.contains("Channel A"), "the channel renders: {body}");
    assert!(
        !body.contains("channel-sub"),
        "no subscribe form without a database: {body}"
    );
    assert!(
        !body.contains("Log in to subscribe"),
        "no login link without a database: {body}"
    );
}

#[tokio::test]
async fn subscriptions_pages_carry_security_headers() {
    let router = app(&ServerConfig::default(), None);
    let (_status, headers, _body) =
        send(router.clone(), "GET", "/ui/subscriptions", None, None, "").await;
    assert_security_headers(&headers);
    let (_status, headers, _body) = send(router, "GET", "/ui/login", None, None, "").await;
    assert_security_headers(&headers);
}

#[tokio::test]
#[ignore = "requires test database"]
async fn subscribe_requires_csrf_403() {
    let test_db = TestDb::new().await;
    register(registration_app(&test_db), "alice").await;
    let router = db_app(&test_db);
    let cookie = format!("rp_session={}", ui_login(router.clone()).await);
    let body = format!("channel_id={CHANNEL_A}&csrf=wrong-token");
    let (status, _headers, text) = send(
        router.clone(),
        "POST",
        "/ui/subscribe",
        Some("http://localhost"),
        Some(&cookie),
        &body,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "a wrong CSRF token is rejected: {text}"
    );
    assert!(
        text.contains(INVALID_CSRF),
        "the body carries the CSRF message: {text}"
    );
    let (status, _headers, text) = send(
        router,
        "POST",
        "/ui/subscribe",
        Some("http://localhost"),
        Some(&cookie),
        &format!("channel_id={CHANNEL_A}"),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "a missing CSRF token is rejected: {text}"
    );
    assert!(
        text.contains(INVALID_CSRF),
        "the body carries the CSRF message: {text}"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn subscribe_rejects_foreign_origin_403() {
    let test_db = TestDb::new().await;
    register(registration_app(&test_db), "alice").await;
    let router = db_app(&test_db);
    let token = ui_login(router.clone()).await;
    let cookie = format!("rp_session={token}");
    let body = format!(
        "channel_id={CHANNEL_A}&csrf={}&next=/ui/subscriptions",
        csrf_of(&token)
    );
    let (status, _headers, text) = send(
        router,
        "POST",
        "/ui/subscribe",
        Some("http://evil.example"),
        Some(&cookie),
        &body,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "a foreign origin is rejected: {text}"
    );
    assert!(
        text.contains(CROSS_SITE),
        "the body carries the cross-site message: {text}"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn subscribe_without_session_redirects_to_login() {
    let test_db = TestDb::new().await;
    register(registration_app(&test_db), "alice").await;
    let router = db_app(&test_db);
    let next = format!("/ui/channel/{CHANNEL_A}");
    let body = format!("channel_id={CHANNEL_A}&csrf=token&next={next}");
    let (status, headers, _text) = send(
        router,
        "POST",
        "/ui/subscribe",
        Some("http://localhost"),
        None,
        &body,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::SEE_OTHER,
        "an anonymous visitor is sent to the login"
    );
    assert_eq!(
        location(&headers),
        Some(format!("/ui/login?next={next}")),
        "the login keeps the next"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn subscribe_invalid_channel_id_400() {
    let test_db = TestDb::new().await;
    register(registration_app(&test_db), "alice").await;
    let router = db_app(&test_db);
    let token = ui_login(router.clone()).await;
    let cookie = format!("rp_session={token}");
    let body = format!(
        "channel_id=not-a-valid-id&csrf={}&next=/ui/subscriptions",
        csrf_of(&token)
    );
    let (status, _headers, text) = send(
        router,
        "POST",
        "/ui/subscribe",
        Some("http://localhost"),
        Some(&cookie),
        &body,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "an invalid channel id is rejected: {text}"
    );
    assert!(
        text.contains(INVALID_REQUEST),
        "the body carries the invalid-request message: {text}"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn subscribe_then_unsubscribe_round_trip() {
    let test_db = TestDb::new().await;
    register(registration_app(&test_db), "alice").await;
    let router = db_app(&test_db);
    let token = ui_login(router.clone()).await;
    let cookie = format!("rp_session={token}");
    let csrf = csrf_of(&token);
    let next = format!("/ui/channel/{CHANNEL_A}");
    let body = format!("channel_id={CHANNEL_A}&csrf={csrf}&next={next}");
    let (status, headers, _text) = send(
        router.clone(),
        "POST",
        "/ui/subscribe",
        Some("http://localhost"),
        Some(&cookie),
        &body,
    )
    .await;
    assert_eq!(status, StatusCode::SEE_OTHER, "the subscribe redirects");
    assert_eq!(
        location(&headers),
        Some(next),
        "the redirect returns to the channel"
    );
    let (status, _headers, text) = send(
        router.clone(),
        "GET",
        "/ui/subscriptions",
        None,
        Some(&cookie),
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the page answers: {text}");
    assert!(
        text.contains(&format!(r#"href="/ui/channel/{CHANNEL_A}""#)),
        "the subscribed channel is listed: {text}"
    );
    assert!(
        text.contains(r#"class="sub-unsub""#),
        "the row carries the unsubscribe form: {text}"
    );
    let body = format!("channel_id={CHANNEL_A}&csrf={csrf}&next=/ui/subscriptions");
    let (status, _headers, _text) = send(
        router.clone(),
        "POST",
        "/ui/unsubscribe",
        Some("http://localhost"),
        Some(&cookie),
        &body,
    )
    .await;
    assert_eq!(status, StatusCode::SEE_OTHER, "the unsubscribe redirects");
    let (status, _headers, text) =
        send(router, "GET", "/ui/subscriptions", None, Some(&cookie), "").await;
    assert_eq!(status, StatusCode::OK, "the page answers");
    assert!(
        text.contains("You are not subscribed to any channel yet."),
        "the empty hint shows: {text}"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn subscribe_next_is_sanitized() {
    let test_db = TestDb::new().await;
    register(registration_app(&test_db), "alice").await;
    let router = db_app(&test_db);
    let token = ui_login(router.clone()).await;
    let cookie = format!("rp_session={token}");
    let csrf = csrf_of(&token);
    let body = format!("channel_id={CHANNEL_A}&csrf={csrf}&next=https://evil.example/exit");
    let (status, headers, _text) = send(
        router.clone(),
        "POST",
        "/ui/subscribe",
        Some("http://localhost"),
        Some(&cookie),
        &body,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::SEE_OTHER,
        "the subscribe itself succeeds"
    );
    assert_eq!(
        location(&headers),
        Some("/ui/".to_string()),
        "the unsafe next is replaced"
    );
    let body = format!("channel_id={CHANNEL_B}&csrf={csrf}&next=/other");
    let (status, headers, _text) = send(
        router,
        "POST",
        "/ui/subscribe",
        Some("http://localhost"),
        Some(&cookie),
        &body,
    )
    .await;
    assert_eq!(status, StatusCode::SEE_OTHER, "the subscribe succeeds");
    assert_eq!(
        location(&headers),
        Some("/ui/".to_string()),
        "a next outside /ui/ is replaced"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn subscriptions_page_lists_channels() {
    let test_db = TestDb::new().await;
    let token = register(registration_app(&test_db), "alice").await;
    let router = db_app(&test_db);
    let (status, _value) = post(
        router.clone(),
        "/subscribe",
        &json!({"channelId": CHANNEL_A}).to_string(),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the first subscription succeeds");
    let (status, _value) = post(
        router.clone(),
        "/subscribe",
        &json!({"channelId": CHANNEL_B}).to_string(),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the second subscription succeeds");
    let cookie = format!("rp_session={}", ui_login(router.clone()).await);
    let (status, _headers, text) =
        send(router, "GET", "/ui/subscriptions", None, Some(&cookie), "").await;
    assert_eq!(status, StatusCode::OK, "the page answers: {text}");
    assert!(
        text.contains(&format!(r#"href="/ui/channel/{CHANNEL_A}""#)),
        "the first channel is listed: {text}"
    );
    assert!(
        text.contains(&format!(r#"href="/ui/channel/{CHANNEL_B}""#)),
        "the second channel is listed: {text}"
    );
    assert!(
        text.contains(r#"class="sub-unsub""#),
        "the rows carry unsubscribe forms: {text}"
    );
    test_db.drop_schema().await;
}

/// 12-14: the subscriptions page fills avatars its rows lack from the
/// refreshed channel display data (lib-3): Twitch follows, and YouTube rows
/// never resolved.
#[tokio::test]
#[ignore = "requires test database"]
async fn subscriptions_page_takes_missing_avatars_from_channel_data() {
    let test_db = TestDb::new().await;
    register(registration_app(&test_db), "alice").await;
    let db = test_db.db();
    let alice = db
        .user_by_username("alice")
        .await
        .expect("the lookup works")
        .expect("alice is registered")
        .id;
    db.subscribe(alice, "youtube", CHANNEL_A)
        .await
        .expect("subscribed");
    db.subscribe_twitch(alice, "4242424242", "On Air", "onair")
        .await
        .expect("followed");
    for (service, id, avatar) in [
        (
            "youtube",
            CHANNEL_A,
            "https://yt3.ggpht.com/channel-a-avatar",
        ),
        (
            "twitch",
            "4242424242",
            "https://static-cdn.jtvnw.net/onair-300x300.png",
        ),
    ] {
        db.upsert_channel_meta(&db::ChannelMetaRow {
            service: service.to_owned(),
            channel_id: id.to_owned(),
            avatar_url: Some(avatar.to_owned()),
            ..Default::default()
        })
        .await
        .expect("the display data stores");
    }
    let router = db_app(&test_db);
    let cookie = format!("rp_session={}", ui_login(router.clone()).await);
    let (status, _headers, body) =
        send(router, "GET", "/ui/subscriptions", None, Some(&cookie), "").await;
    assert_eq!(status, StatusCode::OK, "the page renders: {body}");
    // Owner 12-14: web pages load avatars through the image proxy.
    let base = ServerConfig::default().public_url.proxy_base();
    let proxied = |url: &str| {
        api::proxy_images::proxy_any_image(Some(url.to_owned()), &base, None)
            .expect("an image url proxies")
            .replace('&', "&amp;")
    };
    let youtube = proxied("https://yt3.ggpht.com/channel-a-avatar");
    let twitch = proxied("https://static-cdn.jtvnw.net/onair-300x300.png");
    assert!(
        body.contains(&format!(r#"src="{youtube}""#)),
        "the YouTube row's avatar ({youtube}): {body}"
    );
    assert!(
        twitch.contains("/twitch/") && body.contains(&format!(r#"src="{twitch}""#)),
        "the Twitch row's avatar ({twitch}): {body}"
    );
    test_db.drop_schema().await;
}

/// fix-twitch-unsub: the subscriptions page's unsubscribe form for a Twitch
/// follow (numeric user id, `service=twitch`) removes the follow; it was
/// refused with a 400 by the YouTube id check.
#[tokio::test]
#[ignore = "requires test database"]
async fn a_twitch_follow_can_be_unsubscribed() {
    let test_db = TestDb::new().await;
    register(registration_app(&test_db), "alice").await;
    let db = test_db.db();
    let alice = db
        .user_by_username("alice")
        .await
        .expect("the lookup works")
        .expect("alice is registered")
        .id;
    db.subscribe_twitch(alice, "4242424242", "On Air", "onair")
        .await
        .expect("followed");
    let router = db_app(&test_db);
    let token = ui_login(router.clone()).await;
    let cookie = format!("rp_session={token}");
    let csrf = csrf_of(&token);
    let body = format!("channel_id=4242424242&service=twitch&csrf={csrf}&next=/ui/subscriptions");
    let (status, _headers, text) = send(
        router.clone(),
        "POST",
        "/ui/unsubscribe",
        Some("http://localhost"),
        Some(&cookie),
        &body,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::SEE_OTHER,
        "the unsubscribe redirects: {text}"
    );
    let follows = db
        .list_subscriptions(alice, "twitch")
        .await
        .expect("the follows list");
    assert!(follows.is_empty(), "the follow is gone: {follows:?}");
    // A Twitch id is refused for subscribing here, and a malformed one
    // for unsubscribing.
    for body in [
        format!("channel_id=4242424242&service=twitch&csrf={csrf}"),
        format!("channel_id=UC01234567890123456789AB&service=twitch&csrf={csrf}"),
    ] {
        let path = if body.contains("4242") {
            "/ui/subscribe"
        } else {
            "/ui/unsubscribe"
        };
        let (status, _headers, _text) = send(
            router.clone(),
            "POST",
            path,
            Some("http://localhost"),
            Some(&cookie),
            &body,
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{path} {body}");
    }
    test_db.drop_schema().await;
}
