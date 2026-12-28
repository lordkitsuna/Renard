//! Route tests for the web player's watch-history submission (`POST
//! /ui/history`, phase 5f-4): the validation order, the history attributes
//! on the watch page, and the `hide_watched` feed touch regression.

mod common;

use std::collections::HashMap;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Request, StatusCode, header};
use extractor::{ExtractError, Extractor};
use model::channel::{Channel, ChannelTabPage, StreamsPage};
use model::comments::CommentsPage;
use model::music_search::MusicSearchKind;
use model::playlist::Playlist;
use model::search::{ContentItem, SearchFilter, SearchResult};
use model::streams::{StreamItem, Streams};
use model::video_id::VideoId;
use relay::RelayConfig;
use serde_json::json;
use server::app::app_with_database;
use server::server_config::ServerConfig;
use tower::ServiceExt;

use common::accounts::{NOT_ENABLED, app, post, post_text, register, registration_app};
use db::TestDb;

const ID: &str = "aaaaaaaaaaa";
const CHANNEL_A: &str = "UC01234567890123456789AB";
const CORRECT_LOGIN: &str = "username=alice&password=correct+horse+battery";
const CSP: &str = "default-src 'self'; img-src 'self' data:; \
                  media-src 'self' blob: https:; frame-ancestors 'none'; \
                  base-uri 'none'; form-action 'self'";

/// An extractor whose `streams` answers the test video for `[ID]` and whose
/// `channel` answers the configured uploads for each channel id.
struct HistoryTestExtractor {
    uploads: HashMap<String, Vec<StreamItem>>,
}

impl Extractor for HistoryTestExtractor {
    async fn streams(&self, video_id: &VideoId) -> Result<Streams, ExtractError> {
        if video_id.as_str() == ID {
            Ok(streams())
        } else {
            Err(ExtractError::NotFound)
        }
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
        Err(ExtractError::NotFound)
    }

    async fn music_search(
        &self,
        _query: &str,
        _kind: MusicSearchKind,
    ) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn music_search_next(&self, _token: &str) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn suggestions(&self, _query: &str) -> Result<Vec<String>, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn channel(&self, id: &str) -> Result<Channel, ExtractError> {
        match self.uploads.get(id) {
            Some(items) if !items.is_empty() => {
                let related_streams = items.iter().cloned().map(ContentItem::Stream).collect();
                Ok(Channel {
                    related_streams,
                    ..Default::default()
                })
            }
            _ => Err(ExtractError::NotFound),
        }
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

/// The streams of the test video.
fn streams() -> Streams {
    Streams {
        title: Some("Test Video".to_string()),
        description: Some("A test description.".to_string()),
        thumbnail_url: Some("https://i.ytimg.com/vi/abc/hqdefault.jpg".to_string()),
        uploader: Some("Test Uploader".to_string()),
        uploader_url: Some("/channel/UCaaaaaaaaaaaaaaaaaaaaaa".to_string()),
        views: 1_000,
        duration: 600,
        ..Streams::default()
    }
}

/// An upload with the given title and upload timestamp.
fn item(title: &str, uploaded: i64) -> StreamItem {
    StreamItem {
        title: Some(title.to_owned()),
        uploaded,
        ..Default::default()
    }
}

/// An upload whose url points at the given video id, for watched filtering.
fn item_with_url(title: &str, uploaded: i64, video_id: &str) -> StreamItem {
    StreamItem {
        title: Some(title.to_owned()),
        uploaded,
        url: Some(format!("/watch?v={video_id}")),
        ..Default::default()
    }
}

/// A registration-enabled router backed by the test database and `extractor`.
fn db_app(test_db: &TestDb, extractor: HistoryTestExtractor) -> Router {
    let mut config = ServerConfig::default();
    config.accounts.registration_enabled = true;
    app_with_database(
        &config,
        extractor,
        RelayConfig::default(),
        Some(test_db.db().clone()),
    )
}

/// Sends a GET to the router with the given `rp_session` cookie (when not
/// `None`) and returns the status, the response headers and the body text.
async fn send(router: Router, path: &str, cookie: Option<&str>) -> (StatusCode, HeaderMap, String) {
    let mut builder = Request::builder()
        .uri(path)
        .header(header::HOST, "localhost");
    if let Some(cookie) = cookie {
        builder = builder.header(header::COOKIE, cookie);
    }
    let request = builder.body(Body::empty()).expect("the request builds");
    let response = router.oneshot(request).await.expect("the request succeeds");
    let status = response.status();
    let headers = response.headers().clone();
    let body = to_bytes(response.into_body(), 1024 * 1024)
        .await
        .expect("the body reads");
    (status, headers, String::from_utf8_lossy(&body).to_string())
}

/// Sends a form POST to `/ui/history` with the given cookie, origin and
/// body, returning the status, the response headers and the body text.
async fn post_form(
    router: Router,
    cookie: Option<&str>,
    origin: Option<&str>,
    form: &str,
) -> (StatusCode, HeaderMap, String) {
    let mut builder = Request::builder()
        .method("POST")
        .uri("/ui/history")
        .header(header::HOST, "localhost")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
    if let Some(cookie) = cookie {
        builder = builder.header(header::COOKIE, cookie);
    }
    if let Some(origin) = origin {
        builder = builder.header(header::ORIGIN, origin);
    }
    let request = builder
        .body(Body::from(form.to_string()))
        .expect("the request builds");
    let response = router.oneshot(request).await.expect("the request succeeds");
    let status = response.status();
    let headers = response.headers().clone();
    let body = to_bytes(response.into_body(), 1024 * 1024)
        .await
        .expect("the body reads");
    (status, headers, String::from_utf8_lossy(&body).to_string())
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

/// The web-UI login POST seen under `localhost`, returning the new session
/// token.
async fn ui_login(router: Router) -> String {
    let request = Request::builder()
        .method("POST")
        .uri("/ui/login")
        .header(header::HOST, "localhost")
        .header(header::ORIGIN, "http://localhost")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(CORRECT_LOGIN.to_string()))
        .expect("the request builds");
    let response = router.oneshot(request).await.expect("the request succeeds");
    assert_eq!(
        response.status(),
        StatusCode::SEE_OTHER,
        "the login redirects"
    );
    set_cookie_token(response.headers())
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

/// The `data-history-csrf` token of a watch page body.
fn history_csrf(body: &str) -> String {
    const MARKER: &str = r#"data-history-csrf=""#;
    let start = body
        .find(MARKER)
        .expect("the history csrf attribute is present")
        + MARKER.len();
    let rest = &body[start..];
    let end = rest.find('"').expect("the token is quoted");
    rest[..end].to_string()
}

/// Reads the stored watch row (position, duration, title) for `username`.
async fn watch_row(
    test_db: &TestDb,
    username: &str,
    video_id: &str,
) -> Option<(i64, Option<i64>, Option<String>)> {
    let pool = test_db.db().pool();
    sqlx::query_as(
        "SELECT position_seconds, duration, title FROM watch_history \
         WHERE user_id = (SELECT id FROM users WHERE username = $1) \
           AND video_id = $2",
    )
    .bind(username)
    .bind(video_id)
    .fetch_optional(pool)
    .await
    .expect("the watch row query succeeds")
}

/// Updates the history-enabled flag of the given user directly in the test
/// database.
async fn set_history_enabled(test_db: &TestDb, username: &str, enabled: bool) {
    let pool = test_db.db().pool();
    sqlx::query("UPDATE users SET history_enabled = $2 WHERE username = $1")
        .bind(username)
        .bind(enabled)
        .execute(pool)
        .await
        .expect("the flag updates");
}

#[tokio::test]
async fn history_without_database_is_404() {
    let router = app(&ServerConfig::default(), None);
    let (status, _headers, body) = post_form(
        router,
        None,
        Some("http://localhost"),
        "video_id=aaaaaaaaaaa&position=10&csrf=x",
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "without a database the route 404s"
    );
    assert!(body.contains(NOT_ENABLED), "the not-enabled page shows");
}

#[tokio::test]
async fn history_post_security_headers() {
    let router = app(&ServerConfig::default(), None);
    let (status, headers, _body) = post_form(
        router,
        None,
        Some("http://localhost"),
        "video_id=aaaaaaaaaaa",
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "without a database the route 404s"
    );
    assert_security_headers(&headers);
}

#[tokio::test]
#[ignore = "requires test database"]
async fn history_post_requires_session_401() {
    let test_db = TestDb::new().await;
    let router = db_app(
        &test_db,
        HistoryTestExtractor {
            uploads: HashMap::new(),
        },
    );
    let (status, headers, body) = post_form(
        router,
        None,
        Some("http://localhost"),
        "video_id=aaaaaaaaaaa&position=10&csrf=x",
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "a missing session is 401");
    assert_eq!(body, "", "the 401 body is empty");
    assert!(location(&headers).is_none(), "the 401 never redirects");
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn history_post_requires_csrf_403() {
    let test_db = TestDb::new().await;
    let router = db_app(
        &test_db,
        HistoryTestExtractor {
            uploads: HashMap::new(),
        },
    );
    register(registration_app(&test_db), "alice").await;
    let cookie = format!("rp_session={}", ui_login(router.clone()).await);
    let (status, _headers, body) = post_form(
        router,
        Some(&cookie),
        Some("http://localhost"),
        "video_id=aaaaaaaaaaa&position=10",
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "a missing csrf field is 403");
    assert_eq!(body, "Invalid CSRF token.", "the rejection message shows");
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn history_post_rejects_foreign_origin_403() {
    let test_db = TestDb::new().await;
    let router = db_app(
        &test_db,
        HistoryTestExtractor {
            uploads: HashMap::new(),
        },
    );
    let (status, _headers, body) = post_form(
        router,
        None,
        Some("http://evil.example"),
        "video_id=aaaaaaaaaaa&position=10&csrf=x",
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "a foreign origin is 403");
    assert_eq!(
        body, "Cross-site request rejected.",
        "the rejection message shows"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn history_post_invalid_video_id_400() {
    let test_db = TestDb::new().await;
    let router = db_app(
        &test_db,
        HistoryTestExtractor {
            uploads: HashMap::new(),
        },
    );
    register(registration_app(&test_db), "alice").await;
    let cookie = format!("rp_session={}", ui_login(router.clone()).await);
    let (status, _headers, page) =
        send(router.clone(), &format!("/ui/watch?v={ID}"), Some(&cookie)).await;
    assert_eq!(status, StatusCode::OK, "the watch page answers");
    let csrf = history_csrf(&page);
    let (status, _headers, body) = post_form(
        router,
        Some(&cookie),
        Some("http://localhost"),
        &format!("video_id=not-a-valid-id&position=10&csrf={csrf}"),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "an invalid video id is 400"
    );
    assert_eq!(body, "Invalid request sent.", "the rejection message shows");
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn history_post_writes_row_and_hide_watched_uses_it() {
    let test_db = TestDb::new().await;
    let uploads = [(
        CHANNEL_A.to_string(),
        vec![item_with_url("Watched Upload", 1_700_000_000_000, ID)],
    )];
    let router = db_app(
        &test_db,
        HistoryTestExtractor {
            uploads: uploads.into_iter().collect(),
        },
    );
    let token = register(registration_app(&test_db), "alice").await;
    let (status, _body) = post(
        router.clone(),
        "/subscribe",
        &json!({"channelId": CHANNEL_A}).to_string(),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the subscription succeeds");
    let cookie = format!("rp_session={}", ui_login(router.clone()).await);
    let (status, _headers, page) =
        send(router.clone(), &format!("/ui/watch?v={ID}"), Some(&cookie)).await;
    assert_eq!(status, StatusCode::OK, "the watch page answers");
    let csrf = history_csrf(&page);
    let form = format!("video_id={ID}&position=42&duration=600&title=History+Upload&csrf={csrf}");
    let (status, _headers, _body) = post_form(
        router.clone(),
        Some(&cookie),
        Some("http://localhost"),
        &form,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "the submission 204s");
    let (position, duration, title) = watch_row(&test_db, "alice", ID)
        .await
        .expect("the watch row is written");
    assert_eq!(position, 42, "the position is stored");
    assert_eq!(duration, Some(600), "the duration is stored");
    assert_eq!(
        title,
        Some("History Upload".to_string()),
        "the title is stored"
    );
    let (status, _headers, body) =
        send(router.clone(), "/ui/feed?hide_watched=1", Some(&cookie)).await;
    assert_eq!(status, StatusCode::OK, "the filtered feed answers");
    assert!(
        !body.contains("Watched Upload"),
        "the watched upload is dropped"
    );
    let (_status, _headers, body) = send(router, "/ui/feed", Some(&cookie)).await;
    assert!(
        body.contains("Watched Upload"),
        "without the filter the watched upload shows"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn history_post_respects_history_enabled_false() {
    let test_db = TestDb::new().await;
    let router = db_app(
        &test_db,
        HistoryTestExtractor {
            uploads: HashMap::new(),
        },
    );
    register(registration_app(&test_db), "alice").await;
    set_history_enabled(&test_db, "alice", false).await;
    let cookie = format!("rp_session={}", ui_login(router.clone()).await);
    let (status, _headers, page) =
        send(router.clone(), &format!("/ui/watch?v={ID}"), Some(&cookie)).await;
    assert_eq!(status, StatusCode::OK, "the watch page answers");
    let csrf = history_csrf(&page);
    let form = format!("video_id={ID}&position=10&csrf={csrf}");
    let (status, _headers, _body) =
        post_form(router, Some(&cookie), Some("http://localhost"), &form).await;
    assert_eq!(status, StatusCode::NO_CONTENT, "the submission 204s anyway");
    assert_eq!(
        watch_row(&test_db, "alice", ID).await,
        None,
        "no row is written with history disabled"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn history_post_clamps_position() {
    let test_db = TestDb::new().await;
    let router = db_app(
        &test_db,
        HistoryTestExtractor {
            uploads: HashMap::new(),
        },
    );
    register(registration_app(&test_db), "alice").await;
    let cookie = format!("rp_session={}", ui_login(router.clone()).await);
    let (status, _headers, page) =
        send(router.clone(), &format!("/ui/watch?v={ID}"), Some(&cookie)).await;
    assert_eq!(status, StatusCode::OK, "the watch page answers");
    let csrf = history_csrf(&page);
    let form = format!("video_id={ID}&position=999999&duration=600&csrf={csrf}");
    let (status, _headers, _body) =
        post_form(router, Some(&cookie), Some("http://localhost"), &form).await;
    assert_eq!(status, StatusCode::NO_CONTENT, "the submission 204s");
    let (position, duration, _title) = watch_row(&test_db, "alice", ID)
        .await
        .expect("the watch row is written");
    assert_eq!(position, 600, "the position is clamped to the duration");
    assert_eq!(duration, Some(600), "the duration is stored");
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn feed_hide_watched_visit_still_touches_timestamp() {
    let test_db = TestDb::new().await;
    let token = register(registration_app(&test_db), "alice").await;
    let uploads = [(
        CHANNEL_A.to_string(),
        vec![
            item("Old Video", 1_700_000_000_000),
            item("New Video", 4_000_000_000_000),
        ],
    )];
    let router = db_app(
        &test_db,
        HistoryTestExtractor {
            uploads: uploads.into_iter().collect(),
        },
    );
    let (status, _body) = post(
        router.clone(),
        "/subscribe",
        &json!({"channelId": CHANNEL_A}).to_string(),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the subscription succeeds");
    let cookie = format!("rp_session={}", ui_login(router.clone()).await);
    let (status, _headers, _body) =
        send(router.clone(), "/ui/feed?hide_watched=1", Some(&cookie)).await;
    assert_eq!(status, StatusCode::OK, "the hide-watched visit answers");
    let (status, _headers, body) = send(router, "/ui/feed?since=last", Some(&cookie)).await;
    assert_eq!(status, StatusCode::OK, "the since-last visit answers");
    assert!(
        body.contains("New since your last visit"),
        "the last-visit notice shows"
    );
    assert!(
        !body.contains("Old Video"),
        "uploads before the visit are dropped"
    );
    assert!(
        body.contains("New Video"),
        "uploads after the visit are kept"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn watch_page_exposes_history_attrs_only_when_logged_in() {
    let test_db = TestDb::new().await;
    let router = db_app(
        &test_db,
        HistoryTestExtractor {
            uploads: HashMap::new(),
        },
    );
    register(registration_app(&test_db), "alice").await;
    let cookie = format!("rp_session={}", ui_login(router.clone()).await);
    let (status, _headers, page) =
        send(router.clone(), &format!("/ui/watch?v={ID}"), Some(&cookie)).await;
    assert_eq!(status, StatusCode::OK, "the watch page answers");
    assert!(
        page.contains(r#"data-history-url="/ui/history""#),
        "the history url attribute is present when logged in"
    );
    assert!(
        page.contains("data-history-csrf="),
        "the history csrf attribute is present when logged in"
    );
    let (_status, _headers, page) = send(router, &format!("/ui/watch?v={ID}"), None).await;
    assert!(
        !page.contains("data-history-csrf"),
        "the csrf attribute is absent when logged out"
    );
    assert!(
        !page.contains("data-history-url"),
        "the url attribute is absent when logged out"
    );
    test_db.drop_schema().await;
}

/// web-resume: a position the app stored is where the web player starts,
/// so a video goes on where another device left it.
#[tokio::test]
#[ignore = "requires test database"]
async fn watch_page_resumes_at_the_position_another_device_stored() {
    let test_db = TestDb::new().await;
    let router = db_app(
        &test_db,
        HistoryTestExtractor {
            uploads: HashMap::new(),
        },
    );
    let token = register(registration_app(&test_db), "alice").await;
    let cookie = format!("rp_session={}", ui_login(router.clone()).await);
    let watch = format!("/ui/watch?v={ID}");
    let (_status, _headers, page) = send(router.clone(), &watch, Some(&cookie)).await;
    assert!(
        !page.contains("data-resume"),
        "no data-resume before anything is stored"
    );
    let report = json!({"entries": [{
        "videoId": ID, "position": 300, "duration": 600, "watchedAt": 1_700_000_000_000_i64
    }]});
    let (status, _body, _type) = post_text(
        router.clone(),
        "/x/app/v1/progress",
        &report.to_string(),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "the app's report is stored");
    let (status, _headers, page) = send(router.clone(), &watch, Some(&cookie)).await;
    assert_eq!(status, StatusCode::OK, "the watch page answers");
    assert!(
        page.contains(r#"data-resume="300""#),
        "the stored position reaches the player slot"
    );
    let (_status, _headers, page) = send(router, &watch, None).await;
    assert!(
        !page.contains("data-resume"),
        "a guest gets no stored position"
    );
    test_db.drop_schema().await;
}
