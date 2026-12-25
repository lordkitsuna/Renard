//! Route tests for the server-rendered subscription feed page under `/ui/feed`
//! (phase 5e-1). The no-database responses need no test database; the
//! logged-in responses use it and are marked ignored.

mod common;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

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

use common::accounts::{NOT_ENABLED, app, post, register, registration_app};
use db::TestDb;

const CHANNEL_A: &str = "UC01234567890123456789AB";
const CHANNEL_B: &str = "UC5432109876543210AB12CD";
const CORRECT_LOGIN: &str = "username=alice&password=correct+horse+battery";
const CSP: &str = "default-src 'self'; img-src 'self' data:; \
                    media-src 'self' blob: https:; frame-ancestors 'none'; \
                    base-uri 'none'; form-action 'self'";

/// An extractor whose `channel` returns the configured uploads for each
/// channel id; failing ids answer `NotFound`. `channel_calls` counts the
/// `channel` invocations.
struct FeedStubExtractor {
    uploads: HashMap<String, Vec<StreamItem>>,
    failing: HashSet<String>,
    channel_calls: Arc<AtomicUsize>,
}

impl Extractor for FeedStubExtractor {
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
        self.channel_calls.fetch_add(1, Ordering::SeqCst);
        if self.failing.contains(id) {
            return Err(ExtractError::NotFound);
        }
        let items = self.uploads.get(id).cloned().unwrap_or_default();
        let related_streams: Vec<ContentItem> =
            items.into_iter().map(ContentItem::Stream).collect();
        Ok(Channel {
            related_streams,
            ..Default::default()
        })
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

/// An upload with the given title and upload timestamp.
fn item(title: &str, uploaded: i64) -> StreamItem {
    StreamItem {
        title: Some(title.to_owned()),
        uploaded,
        ..Default::default()
    }
}

/// An upload that reports neither a duration nor a date, like an RSS feed
/// entry.
fn rss_item(title: &str) -> StreamItem {
    StreamItem {
        title: Some(title.to_owned()),
        duration: -1,
        uploaded: -1,
        ..Default::default()
    }
}

/// An upload that reports its channel name and url, for the grouped view.
fn channel_item(title: &str, uploaded: i64, channel_id: &str, name: &str) -> StreamItem {
    StreamItem {
        title: Some(title.to_owned()),
        uploaded,
        uploader_name: Some(name.to_owned()),
        uploader_url: Some(format!("/channel/{channel_id}")),
        ..Default::default()
    }
}

/// An extractor answering the given uploads for the given channel ids.
fn feed_extractor(uploads: &[(&str, Vec<StreamItem>)]) -> FeedStubExtractor {
    FeedStubExtractor {
        uploads: uploads
            .iter()
            .map(|(channel_id, items)| (channel_id.to_string(), items.clone()))
            .collect(),
        failing: HashSet::new(),
        channel_calls: Arc::new(AtomicUsize::new(0)),
    }
}

/// A registration-enabled router backed by the test database and `extractor`.
fn db_app(test_db: &TestDb, extractor: FeedStubExtractor) -> Router {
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

#[tokio::test]
async fn ui_feed_without_database_is_html_404() {
    let (status, headers, body) = send(app(&ServerConfig::default(), None), "/ui/feed", None).await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "no database means accounts are disabled"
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
async fn ui_feed_more_without_database_is_html_404() {
    let (status, headers, body) =
        send(app(&ServerConfig::default(), None), "/ui/feed/more", None).await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "no database means accounts are disabled"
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
async fn feed_pages_carry_security_headers() {
    let router = app(&ServerConfig::default(), None);
    let (_status, headers, _body) = send(router.clone(), "/ui/feed", None).await;
    assert_security_headers(&headers);
    let (_status, headers, _body) = send(router, "/ui/feed/more", None).await;
    assert_security_headers(&headers);
}

#[tokio::test]
#[ignore = "requires test database"]
async fn feed_requires_login_redirects_to_login() {
    let test_db = TestDb::new().await;
    let router = db_app(&test_db, feed_extractor(&[]));
    let (status, headers, _body) = send(router, "/ui/feed", None).await;
    assert_eq!(
        status,
        StatusCode::SEE_OTHER,
        "an unsigned visitor is redirected"
    );
    assert_eq!(
        location(&headers).as_deref(),
        Some("/ui/login?next=/ui/feed"),
        "the redirect continues on the feed after the login"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn feed_more_without_session_returns_login_fragment() {
    let test_db = TestDb::new().await;
    let router = db_app(&test_db, feed_extractor(&[]));
    let (status, _headers, body) = send(router, "/ui/feed/more", None).await;
    assert_eq!(status, StatusCode::OK, "the fragment answers 200");
    assert!(
        body.contains(r#"class="error""#),
        "the fragment is an error box"
    );
    assert!(
        body.contains("/ui/login?next=/ui/feed"),
        "the box links to the sign-in page"
    );
    assert!(
        !body.contains("<!DOCTYPE"),
        "the fragment carries no layout"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn feed_logged_in_renders_subscriptions() {
    let test_db = TestDb::new().await;
    let token = register(registration_app(&test_db), "alice").await;
    let uploads = [
        (CHANNEL_A, vec![item("Alpha Video One", 1_700_000_000_000)]),
        (CHANNEL_B, vec![item("Beta Video", 1_690_000_000_000)]),
    ];
    let router = db_app(&test_db, feed_extractor(&uploads));
    let (status, _body) = post(
        router.clone(),
        "/subscribe",
        &json!({"channelId": CHANNEL_A}).to_string(),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the first subscription succeeds");
    let (status, _body) = post(
        router.clone(),
        "/subscribe",
        &json!({"channelId": CHANNEL_B}).to_string(),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the second subscription succeeds");
    let cookie = format!("rp_session={}", ui_login(router.clone()).await);
    let (status, _headers, body) = send(router, "/ui/feed", Some(&cookie)).await;
    assert_eq!(status, StatusCode::OK, "the feed answers");
    assert!(
        body.contains("Alpha Video One"),
        "the feed shows the subscribed uploads"
    );
    assert!(body.contains("Beta Video"), "both channels are in the feed");
    assert!(
        body.contains(r#"href="/ui/feed""#),
        "the layout carries the Feed link"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ui_feed_rss_item_has_no_live_badge() {
    let test_db = TestDb::new().await;
    let token = register(registration_app(&test_db), "alice").await;
    let uploads = [(CHANNEL_A, vec![rss_item("RSS Upload")])];
    let router = db_app(&test_db, feed_extractor(&uploads));
    let (status, _body) = post(
        router.clone(),
        "/subscribe",
        &json!({"channelId": CHANNEL_A}).to_string(),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the subscription succeeds");
    let cookie = format!("rp_session={}", ui_login(router.clone()).await);
    let (status, _headers, body) = send(router, "/ui/feed", Some(&cookie)).await;
    assert_eq!(status, StatusCode::OK, "the feed answers");
    assert!(body.contains("RSS Upload"), "the item renders: {body}");
    assert!(
        !body.contains("badge-live"),
        "an RSS item with an unknown duration carries no live badge: {body}"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn feed_group_by_channel_renders_headings() {
    let test_db = TestDb::new().await;
    let token = register(registration_app(&test_db), "alice").await;
    let uploads = [
        (
            CHANNEL_A,
            vec![
                channel_item("Alpha Video One", 1_700_000_000_000, CHANNEL_A, "Chan A"),
                channel_item("Alpha Video Two", 1_690_000_000_000, CHANNEL_A, "Chan A"),
            ],
        ),
        (
            CHANNEL_B,
            vec![channel_item(
                "Beta Video",
                1_695_000_000_000,
                CHANNEL_B,
                "Chan B",
            )],
        ),
    ];
    let router = db_app(&test_db, feed_extractor(&uploads));
    let (status, _body) = post(
        router.clone(),
        "/subscribe",
        &json!({"channelId": CHANNEL_A}).to_string(),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the subscription succeeds");
    let cookie = format!("rp_session={}", ui_login(router.clone()).await);
    let (status, _headers, body) = send(router, "/ui/feed?group=channel", Some(&cookie)).await;
    assert_eq!(status, StatusCode::OK, "the feed answers");
    assert!(
        body.contains(r#"<h2 class="feed-group">"#),
        "the grouped view has channel headings"
    );
    assert!(
        body.contains("Chan A"),
        "the group heading names the channel"
    );
    assert!(
        body.contains(&format!(r#"href="/ui/channel/{CHANNEL_A}""#)),
        "the group links to the channel page"
    );
    assert!(
        !body.contains("Load more"),
        "the grouped view has no load-more control"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn feed_more_offset_is_clamped() {
    let test_db = TestDb::new().await;
    let token = register(registration_app(&test_db), "alice").await;
    let uploads = [(CHANNEL_A, vec![item("Alpha Video One", 1_700_000_000_000)])];
    let router = db_app(&test_db, feed_extractor(&uploads));
    let (status, _body) = post(
        router.clone(),
        "/subscribe",
        &json!({"channelId": CHANNEL_A}).to_string(),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the subscription succeeds");
    let cookie = format!("rp_session={}", ui_login(router.clone()).await);
    let (status, _headers, body) =
        send(router, "/ui/feed/more?offset=99999999", Some(&cookie)).await;
    assert_eq!(status, StatusCode::OK, "the clamped offset answers");
    assert!(
        body.contains(r#"class="results""#),
        "the fragment is an empty results box"
    );
    assert!(
        !body.contains("Load more"),
        "past the end there is no further load-more"
    );
    test_db.drop_schema().await;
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

/// Records a youtube watch-history row for the user `username`.
async fn record_watch(test_db: &TestDb, username: &str, video_id: &str) {
    let pool = test_db.db().pool();
    sqlx::query(
        "INSERT INTO watch_history (user_id, video_id) \
         SELECT id, $1 FROM users WHERE username = $2",
    )
    .bind(video_id)
    .bind(username)
    .execute(pool)
    .await
    .expect("the watched row inserts");
}

#[tokio::test]
#[ignore = "requires test database"]
async fn feed_hide_watched_drops_seen_video() {
    let test_db = TestDb::new().await;
    let token = register(registration_app(&test_db), "alice").await;
    record_watch(&test_db, "alice", "dQw4w9WgXcQ").await;
    let uploads = [(
        CHANNEL_A,
        vec![
            item_with_url("Watched Video", 1_700_000_000_000, "dQw4w9WgXcQ"),
            item_with_url("Fresh Video", 1_710_000_000_000, "abcdefghijk"),
        ],
    )];
    let router = db_app(&test_db, feed_extractor(&uploads));
    let (status, _body) = post(
        router.clone(),
        "/subscribe",
        &json!({"channelId": CHANNEL_A}).to_string(),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the subscription succeeds");
    let cookie = format!("rp_session={}", ui_login(router.clone()).await);
    let (status, _headers, body) =
        send(router.clone(), "/ui/feed?hide_watched=1", Some(&cookie)).await;
    assert_eq!(status, StatusCode::OK, "the filtered feed answers");
    assert!(
        !body.contains("Watched Video"),
        "the watched upload is dropped"
    );
    assert!(body.contains("Fresh Video"), "the unseen upload is kept");
    let (_status, _headers, body) = send(router, "/ui/feed", Some(&cookie)).await;
    assert!(
        body.contains("Watched Video"),
        "without the filter the watched upload shows"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn feed_since_last_first_visit_shows_notice() {
    let test_db = TestDb::new().await;
    let token = register(registration_app(&test_db), "alice").await;
    let uploads = [(CHANNEL_A, vec![item("Alpha Video One", 1_700_000_000_000)])];
    let router = db_app(&test_db, feed_extractor(&uploads));
    let (status, _body) = post(
        router.clone(),
        "/subscribe",
        &json!({"channelId": CHANNEL_A}).to_string(),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the subscription succeeds");
    let cookie = format!("rp_session={}", ui_login(router.clone()).await);
    let (status, _headers, body) = send(router, "/ui/feed?since=last", Some(&cookie)).await;
    assert_eq!(status, StatusCode::OK, "the filtered feed answers");
    assert!(
        body.contains("No previous visit recorded yet."),
        "the first-visit notice shows"
    );
    assert!(
        body.contains("Alpha Video One"),
        "without a previous visit nothing is filtered"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn feed_plain_visit_touches_timestamp() {
    let test_db = TestDb::new().await;
    let token = register(registration_app(&test_db), "alice").await;
    let uploads = [(
        CHANNEL_A,
        vec![
            item("Old Video", 1_700_000_000_000),
            item("New Video", 4_000_000_000_000),
        ],
    )];
    let router = db_app(&test_db, feed_extractor(&uploads));
    let (status, _body) = post(
        router.clone(),
        "/subscribe",
        &json!({"channelId": CHANNEL_A}).to_string(),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the subscription succeeds");
    let cookie = format!("rp_session={}", ui_login(router.clone()).await);
    let (status, _headers, _body) = send(router.clone(), "/ui/feed", Some(&cookie)).await;
    assert_eq!(status, StatusCode::OK, "the plain visit answers");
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
async fn feed_since_param_does_not_touch_timestamp() {
    let test_db = TestDb::new().await;
    let token = register(registration_app(&test_db), "alice").await;
    let uploads = [(CHANNEL_A, vec![item("Alpha Video One", 1_700_000_000_000)])];
    let router = db_app(&test_db, feed_extractor(&uploads));
    let (status, _body) = post(
        router.clone(),
        "/subscribe",
        &json!({"channelId": CHANNEL_A}).to_string(),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the subscription succeeds");
    let cookie = format!("rp_session={}", ui_login(router.clone()).await);
    let (status, _headers, body) = send(router.clone(), "/ui/feed?since=1", Some(&cookie)).await;
    assert_eq!(status, StatusCode::OK, "the numeric since answers");
    assert!(
        body.contains("Alpha Video One"),
        "the upload after the threshold shows"
    );
    let (_status, _headers, body) = send(router, "/ui/feed?since=last", Some(&cookie)).await;
    assert!(
        body.contains("No previous visit recorded yet."),
        "the since request did not record a visit"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn feed_more_does_not_touch_timestamp() {
    let test_db = TestDb::new().await;
    let token = register(registration_app(&test_db), "alice").await;
    let uploads = [(CHANNEL_A, vec![item("Alpha Video One", 1_700_000_000_000)])];
    let router = db_app(&test_db, feed_extractor(&uploads));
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
        send(router.clone(), "/ui/feed/more?offset=0", Some(&cookie)).await;
    assert_eq!(status, StatusCode::OK, "the load-more fragment answers");
    let (_status, _headers, body) = send(router, "/ui/feed?since=last", Some(&cookie)).await;
    assert!(
        body.contains("No previous visit recorded yet."),
        "the load-more fragment did not record a visit"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn feed_filters_carry_into_load_more() {
    let test_db = TestDb::new().await;
    let token = register(registration_app(&test_db), "alice").await;
    let uploads: Vec<StreamItem> = (0..61)
        .map(|i| item(&format!("Feed Video {i}"), 1_700_000_000_000 + i as i64))
        .collect();
    let router = db_app(&test_db, feed_extractor(&[(CHANNEL_A, uploads)]));
    let (status, _body) = post(
        router.clone(),
        "/subscribe",
        &json!({"channelId": CHANNEL_A}).to_string(),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the subscription succeeds");
    let cookie = format!("rp_session={}", ui_login(router.clone()).await);
    let (status, _headers, body) =
        send(router, "/ui/feed?hide_watched=1&since=1", Some(&cookie)).await;
    assert_eq!(status, StatusCode::OK, "the filtered feed answers");
    assert!(
        body.contains("offset=60&amp;hide_watched=1&amp;since=1"),
        "the load-more link carries the filters"
    );
    test_db.drop_schema().await;
}

/// lib-6 in the web UI: a subscribed YouTube channel's stream that is live
/// right now (`youtube_live`) gets the LIVE badge in the feed and a row in
/// the "Live now" strip.
#[tokio::test]
#[ignore = "requires test database"]
async fn ui_feed_marks_youtube_live_streams() {
    let test_db = TestDb::new().await;
    let token = register(registration_app(&test_db), "alice").await;
    let mut stream = item("Night radio", 1_700_000_000_000);
    stream.url = Some("/watch?v=livestream01".to_owned());
    stream.duration = 3_600;
    let uploads = [(CHANNEL_A, vec![stream])];
    let router = db_app(&test_db, feed_extractor(&uploads));
    let (status, _body) = post(
        router.clone(),
        "/subscribe",
        &json!({"channelId": CHANNEL_A}).to_string(),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the subscription succeeds");
    test_db
        .db()
        .replace_youtube_live(
            CHANNEL_A,
            &[db::YoutubeLiveItem {
                video_id: "livestream01".to_string(),
                title: Some("Night radio".to_string()),
                viewers: Some(88),
                thumbnail_url: None,
            }],
            5_000,
        )
        .await
        .expect("the live row stores");
    let cookie = format!("rp_session={}", ui_login(router.clone()).await);
    let (status, _headers, body) = send(router, "/ui/feed", Some(&cookie)).await;
    assert_eq!(status, StatusCode::OK, "the feed answers");
    assert!(body.contains("Night radio"), "the item renders: {body}");
    assert!(
        body.contains("badge-live"),
        "the live stream's card carries the LIVE badge: {body}"
    );
    assert!(
        body.contains(r#"class="live-now""#)
            && body.contains(r#"href="/watch?v=livestream01""#)
            && body.contains("88 watching"),
        "the strip links the stream: {body}"
    );
    test_db.drop_schema().await;
}

/// twitch-feed-1: the feed shows the followed Twitch channels' broadcasts
/// next to the YouTube uploads; `source=youtube` and `source=twitch` show
/// one service, and the buttons offer all three.
#[tokio::test]
#[ignore = "requires test database"]
async fn feed_mixes_twitch_and_filters_by_service() {
    let test_db = TestDb::new().await;
    let token = register(registration_app(&test_db), "alice").await;
    let uploads = [(CHANNEL_A, vec![item("Alpha Video One", 1_700_000_000_000)])];
    let router = db_app(&test_db, feed_extractor(&uploads));
    let (status, _body) = post(
        router.clone(),
        "/subscribe",
        &json!({"channelId": CHANNEL_A}).to_string(),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the subscription succeeds");
    let db = test_db.db();
    let user = db
        .user_by_username("alice")
        .await
        .expect("the user is read")
        .expect("the user exists");
    db.subscribe_twitch(user.id, "100000001", "Chan", "chan")
        .await
        .expect("the follow is stored");
    db.store_twitch_vods(
        "100000001",
        &[db::TwitchVodRow {
            vod_id: "2611".to_owned(),
            uploaded_ms: 1_710_000_000_000,
            payload: json!({
                "type": "stream", "title": "Twitch Speedrun", "login": "chan",
                "vodId": "2611", "vodChecked": true, "duration": 3600,
                "expiresAt": i64::MAX,
            }),
        }],
    )
    .await
    .expect("the broadcast is stored");
    let cookie = format!("rp_session={}", ui_login(router.clone()).await);

    let (status, _headers, body) = send(router.clone(), "/ui/feed", Some(&cookie)).await;
    assert_eq!(status, StatusCode::OK, "the feed answers");
    assert!(body.contains("Alpha Video One"), "YouTube is in the feed");
    assert!(
        body.contains("Twitch Speedrun"),
        "Twitch is in the feed: {body}"
    );
    assert!(
        body.contains(r#"href="/ui/tw/v/2611""#),
        "the card opens the VOD"
    );
    assert!(
        body.find("Twitch Speedrun") < body.find("Alpha Video One"),
        "newest first across services"
    );
    assert!(
        body.contains(r#"href="/ui/feed?source=twitch""#),
        "the Twitch button"
    );
    assert!(
        body.contains(r#"href="/ui/feed?source=youtube""#),
        "the YouTube button"
    );

    let (_, _, body) = send(router.clone(), "/ui/feed?source=twitch", Some(&cookie)).await;
    assert!(body.contains("Twitch Speedrun"));
    assert!(
        !body.contains("Alpha Video One"),
        "no YouTube on the Twitch view"
    );

    let (_, _, body) = send(router.clone(), "/ui/feed?source=youtube", Some(&cookie)).await;
    assert!(body.contains("Alpha Video One"));
    assert!(
        !body.contains("Twitch Speedrun"),
        "no Twitch on the YouTube view"
    );

    let (_, _, body) = send(router, "/ui/feed?group=channel", Some(&cookie)).await;
    assert!(
        body.contains(r#"href="/ui/tw/chan""#),
        "a Twitch channel group: {body}"
    );

    test_db.drop_schema().await;
}
