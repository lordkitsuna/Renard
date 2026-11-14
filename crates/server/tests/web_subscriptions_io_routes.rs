//! Route tests for the subscription import/export routes of phase 5e-3:
//! `GET /ui/subscriptions/export?format=...` and
//! `POST /ui/subscriptions/import`. The no-database responses need no test
//! database; the signed-in responses use it and are marked ignored. The
//! multipart bodies are built by hand with a fixed boundary, so no test
//! dependency is needed.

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
use server::app::app_with_database;
use server::server_config::ServerConfig;
use tower::ServiceExt;

use common::accounts::{NOT_ENABLED, app, register, registration_app};

const CHANNEL_A: &str = "UC01234567890123456789AB";
const CHANNEL_B: &str = "UC5432109876543210AB12CD";
const CROSS_SITE: &str = "Cross-site request rejected.";
const INVALID_CSRF: &str = "Invalid CSRF token.";
const TOO_LARGE: &str = "The request body is too large.";
const UNRECOGNIZED: &str = "Unrecognized or empty import file.";
const LOGIN_TARGET: &str = "/ui/login?next=/ui/subscriptions";
const CORRECT_LOGIN: &str = "username=alice&password=correct+horse+battery";
const CSP: &str = "default-src 'self'; img-src 'self' data: https:; \
                    media-src 'self' blob: https:; frame-ancestors 'none'; \
                    base-uri 'none'; form-action 'self'";
const BOUNDARY: &str = "piped-test-boundary";

/// An extractor that returns `NotFound` for everything, so the tests need
/// no network and no data directory.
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

    async fn channel(&self, _id: &str) -> Result<Channel, ExtractError> {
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

/// Sends a request with the given `Origin` and `rp_session` cookie (when
/// not `None`) and returns the status, the response headers and the body
/// text.
async fn send(
    router: Router,
    method: &str,
    path: &str,
    origin: Option<&str>,
    cookie: Option<&str>,
    body: &str,
) -> (StatusCode, HeaderMap, String) {
    send_bytes(router, method, path, origin, cookie, None, body.as_bytes()).await
}

/// Sends a request with a raw body and an optional content type, and
/// returns the status, the response headers and the body text.
async fn send_bytes(
    router: Router,
    method: &str,
    path: &str,
    origin: Option<&str>,
    cookie: Option<&str>,
    content_type: Option<&str>,
    body: &[u8],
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
    if let Some(content_type) = content_type {
        builder = builder.header(header::CONTENT_TYPE, content_type);
    }
    let request = builder
        .body(Body::from(body.to_vec()))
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
        reqwest::Client::new(),
        ChannelStubExtractor,
        RelayConfig::default(),
        Some(test_db.db().clone()),
    )
}

/// The content type and the multipart body of an import form post with the
/// given CSRF value and file bytes (a `None` file leaves out the file part).
fn multipart_body(csrf: Option<&str>, file: Option<(&str, &[u8])>) -> (String, Vec<u8>) {
    let mut body = Vec::new();
    if let Some(csrf) = csrf {
        body.extend_from_slice(
            format!(
                "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"csrf\"\r\n\r\n{csrf}\r\n"
            )
            .as_bytes(),
        );
    }
    if let Some((filename, file)) = file {
        body.extend_from_slice(
            format!(
                "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\nContent-Type: application/octet-stream\r\n\r\n"
            )
            .as_bytes(),
        );
        body.extend_from_slice(file);
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{BOUNDARY}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={BOUNDARY}"), body)
}

/// Sends a multipart import form post and returns the status, the response
/// headers and the body text.
async fn send_import(
    router: Router,
    origin: Option<&str>,
    cookie: Option<&str>,
    csrf: Option<&str>,
    file: Option<(&str, &[u8])>,
) -> (StatusCode, HeaderMap, String) {
    let (content_type, body) = multipart_body(csrf, file);
    send_bytes(
        router,
        "POST",
        "/ui/subscriptions/import",
        origin,
        cookie,
        Some(&content_type),
        &body,
    )
    .await
}

/// The Piped export form of the given channel ids and names.
fn piped_json(ids_and_names: &[(&str, &str)]) -> String {
    let entries: Vec<String> = ids_and_names
        .iter()
        .map(|(id, name)| {
            format!(
                r#"{{"service_id":0,"url":"https://www.youtube.com/channel/{id}","name":"{name}"}}"#
            )
        })
        .collect();
    format!(
        r#"{{"format":"Piped","version":1,"subscriptions":[{}]}}"#,
        entries.join(",")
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
async fn import_without_database_is_404() {
    let (status, _headers, body) = send_import(
        app(&ServerConfig::default(), None),
        Some("http://localhost"),
        None,
        Some("csrf-token"),
        Some(("subs.json", br#"[]"#)),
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
async fn export_without_database_is_404() {
    let (status, _headers, body) = send(
        app(&ServerConfig::default(), None),
        "GET",
        "/ui/subscriptions/export?format=piped",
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
async fn export_unknown_format_is_400_or_404_without_db() {
    // Without a database the session extractor answers `NotEnabled` before
    // the handler sees the format, so the unknown format cannot win here;
    // with a database the handler returns 400 for the unknown name.
    let (status, _headers, body) = send(
        app(&ServerConfig::default(), None),
        "GET",
        "/ui/subscriptions/export?format=bogus",
        None,
        None,
        "",
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "the session check precedes the format check without a database"
    );
    assert!(
        body.contains(NOT_ENABLED),
        "the body carries the accounts-disabled message: {body}"
    );
}

#[tokio::test]
async fn subscriptions_io_pages_carry_security_headers() {
    let router = app(&ServerConfig::default(), None);
    let (_status, headers, _body) =
        send(router.clone(), "GET", "/ui/subscriptions", None, None, "").await;
    assert_security_headers(&headers);
    let (_status, headers, _body) = send(
        router.clone(),
        "GET",
        "/ui/subscriptions/export?format=piped",
        None,
        None,
        "",
    )
    .await;
    assert_security_headers(&headers);
    let (_status, headers, _body) = send_import(
        router,
        Some("http://localhost"),
        None,
        Some("csrf-token"),
        Some(("subs.json", br#"[]"#)),
    )
    .await;
    assert_security_headers(&headers);
}

#[tokio::test]
#[ignore = "requires test database"]
async fn export_requires_session_redirects() {
    let test_db = TestDb::new().await;
    register(registration_app(&test_db), "alice").await;
    let router = db_app(&test_db);
    let (status, headers, _text) = send(
        router,
        "GET",
        "/ui/subscriptions/export?format=piped",
        None,
        None,
        "",
    )
    .await;
    assert_eq!(
        status,
        StatusCode::SEE_OTHER,
        "an anonymous visitor is sent to the login"
    );
    assert_eq!(
        location(&headers),
        Some(LOGIN_TARGET.to_string()),
        "the login carries the subscriptions page as the next"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn export_piped_matches_x_route_body() {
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
        "the subscribe redirects: {text}"
    );
    let (status, headers, export) = send(
        router,
        "GET",
        "/ui/subscriptions/export?format=piped",
        None,
        Some(&cookie),
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the export succeeds: {export}");
    assert_eq!(
        headers
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok()),
        Some("application/json; charset=utf-8"),
        "the piped export is JSON"
    );
    assert_eq!(
        headers
            .get(header::CONTENT_DISPOSITION)
            .and_then(|v| v.to_str().ok()),
        Some(r#"attachment; filename="piped-subscriptions.json""#),
        "the export downloads as an attachment"
    );
    assert!(
        export.contains(CHANNEL_A),
        "the body carries the channel id: {export}"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn import_requires_csrf_403() {
    let test_db = TestDb::new().await;
    register(registration_app(&test_db), "alice").await;
    let router = db_app(&test_db);
    let cookie = format!("rp_session={}", ui_login(router.clone()).await);
    let (status, _headers, text) = send_import(
        router,
        Some("http://localhost"),
        Some(&cookie),
        Some("wrong-token"),
        Some(("subs.json", piped_json(&[(CHANNEL_A, "alpha")]).as_bytes())),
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
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn import_rejects_foreign_origin_403() {
    let test_db = TestDb::new().await;
    register(registration_app(&test_db), "alice").await;
    let router = db_app(&test_db);
    let token = ui_login(router.clone()).await;
    let cookie = format!("rp_session={token}");
    let (status, _headers, text) = send_import(
        router,
        Some("http://evil.example"),
        Some(&cookie),
        Some(&csrf_of(&token)),
        Some(("subs.json", piped_json(&[(CHANNEL_A, "alpha")]).as_bytes())),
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
async fn import_invalid_file_is_400() {
    let test_db = TestDb::new().await;
    register(registration_app(&test_db), "alice").await;
    let router = db_app(&test_db);
    let token = ui_login(router.clone()).await;
    let cookie = format!("rp_session={token}");
    let (status, _headers, text) = send_import(
        router,
        Some("http://localhost"),
        Some(&cookie),
        Some(&csrf_of(&token)),
        Some(("subs.txt", b"not a subscription file")),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "an unrecognized file is rejected: {text}"
    );
    assert!(
        text.contains(UNRECOGNIZED),
        "the body carries the unrecognized message: {text}"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn import_piped_then_export_round_trip() {
    let test_db = TestDb::new().await;
    register(registration_app(&test_db), "alice").await;
    let router = db_app(&test_db);
    let token = ui_login(router.clone()).await;
    let cookie = format!("rp_session={token}");
    let csrf = csrf_of(&token);
    let file = piped_json(&[(CHANNEL_A, "alpha"), (CHANNEL_B, "beta")]);
    let (status, headers, _text) = send_import(
        router.clone(),
        Some("http://localhost"),
        Some(&cookie),
        Some(&csrf),
        Some(("subs.json", file.as_bytes())),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::SEE_OTHER,
        "the import redirects to the list page"
    );
    assert_eq!(
        location(&headers),
        Some("/ui/subscriptions?imported=2".to_string()),
        "the redirect carries the newly added count"
    );
    let (status, _headers, export) = send(
        router.clone(),
        "GET",
        "/ui/subscriptions/export?format=piped",
        None,
        Some(&cookie),
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the export succeeds: {export}");
    assert!(
        export.contains(CHANNEL_A) && export.contains(CHANNEL_B),
        "the export carries both channels: {export}"
    );
    let (status, headers, _text) = send_import(
        router,
        Some("http://localhost"),
        Some(&cookie),
        Some(&csrf),
        Some(("subs.json", file.as_bytes())),
    )
    .await;
    assert_eq!(status, StatusCode::SEE_OTHER, "the second import redirects");
    assert_eq!(
        location(&headers),
        Some("/ui/subscriptions?imported=0".to_string()),
        "the import is idempotent"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn import_too_large_is_413() {
    let test_db = TestDb::new().await;
    register(registration_app(&test_db), "alice").await;
    let router = db_app(&test_db);
    let token = ui_login(router.clone()).await;
    let cookie = format!("rp_session={token}");
    // The file exceeds MAX_IMPORT_BYTES but stays under the route's body
    // limit (MAX_IMPORT_BYTES plus 16 KiB), so the handler's size check
    // answers instead of the extractor.
    let file = vec![b'x'; 2_010_000];
    let (status, _headers, text) = send_import(
        router,
        Some("http://localhost"),
        Some(&cookie),
        Some(&csrf_of(&token)),
        Some(("subs.txt", &file)),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::PAYLOAD_TOO_LARGE,
        "an oversized file is rejected: {text}"
    );
    assert!(
        text.contains(TOO_LARGE),
        "the body carries the size message: {text}"
    );
    test_db.drop_schema().await;
}
