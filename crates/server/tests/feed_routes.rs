//! Integration tests for the feed routes: /feed, /feed/rss and their
//! unauthenticated variants. The unauthenticated routes need no database;
//! the account routes need the test database and are marked ignored.

mod common;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::Router;
use axum::body::to_bytes;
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
use server::app::{app, app_with_database};
use server::server_config::ServerConfig;
use tower::ServiceExt;

use common::accounts::{post, register};
use db::TestDb;

const CHANNEL_A: &str = "UC01234567890123456789AB";
const CHANNEL_B: &str = "UC5432109876543210AB12CD";

/// An extractor whose `channel` returns the configured uploads for each
/// channel id; failing ids answer `NotFound`. Every other method mirrors
/// `StubExtractor`. `channel_calls` counts the `channel` invocations.
pub struct FeedStubExtractor {
    pub uploads: HashMap<String, Vec<StreamItem>>,
    pub failing: HashSet<String>,
    pub channel_calls: Arc<AtomicUsize>,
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

fn item(title: &str, uploaded: i64) -> StreamItem {
    StreamItem {
        title: Some(title.to_owned()),
        uploaded,
        ..Default::default()
    }
}

fn feed_extractor(uploads: &[(&str, Vec<StreamItem>)]) -> FeedStubExtractor {
    feed_extractor_with_failures(uploads, &[])
}

fn feed_extractor_with_failures(
    uploads: &[(&str, Vec<StreamItem>)],
    failing: &[&str],
) -> FeedStubExtractor {
    let (extractor, _channel_calls) = feed_extractor_counting_with_failures(uploads, failing);
    extractor
}

/// Like `feed_extractor_with_failures`, but also hands back the
/// channel-call counter.
fn feed_extractor_counting_with_failures(
    uploads: &[(&str, Vec<StreamItem>)],
    failing: &[&str],
) -> (FeedStubExtractor, Arc<AtomicUsize>) {
    let channel_calls = Arc::new(AtomicUsize::new(0));
    let extractor = FeedStubExtractor {
        uploads: uploads
            .iter()
            .map(|(channel_id, items)| (channel_id.to_string(), items.clone()))
            .collect(),
        failing: failing
            .iter()
            .map(|channel_id| channel_id.to_string())
            .collect(),
        channel_calls: Arc::clone(&channel_calls),
    };
    (extractor, channel_calls)
}

/// A stub extractor that also hands back its channel-call counter.
fn feed_extractor_counting(
    uploads: &[(&str, Vec<StreamItem>)],
) -> (FeedStubExtractor, Arc<AtomicUsize>) {
    feed_extractor_counting_with_failures(uploads, &[])
}

/// Sends a request to a router built with `extractor` and returns the status,
/// the headers and the body as text.
async fn call(
    method: &str,
    path: &str,
    body: Option<&str>,
    extractor: FeedStubExtractor,
) -> (StatusCode, HeaderMap, String) {
    let router = app(&ServerConfig::default(), extractor, RelayConfig::default());
    let mut builder = Request::builder().method(method).uri(path);
    if body.is_some() {
        builder = builder.header(header::CONTENT_TYPE, "application/json");
    }
    let request = builder
        .body(body.unwrap_or_default().to_string())
        .expect("the request builds");
    let response = router.oneshot(request).await.expect("the request succeeds");
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = to_bytes(response.into_body(), 4096)
        .await
        .expect("the body reads");
    (
        status,
        headers,
        String::from_utf8_lossy(&bytes).into_owned(),
    )
}

fn titles(value: &serde_json::Value) -> Vec<&str> {
    value
        .as_array()
        .expect("an array is returned")
        .iter()
        .map(|entry| entry["title"].as_str().expect("a title"))
        .collect()
}

fn cache_control(headers: &HeaderMap) -> Option<String> {
    headers
        .get(header::CACHE_CONTROL)
        .map(|value| value.to_str().expect("cache-control is utf-8").to_owned())
}

#[tokio::test]
async fn unauthenticated_feed_merges_newest_first() {
    let path = format!("/feed/unauthenticated?channels={CHANNEL_A},{CHANNEL_B}");
    let extractor = feed_extractor(&[
        (CHANNEL_A, vec![item("a-old", 100), item("a-new", 300)]),
        (CHANNEL_B, vec![item("b-mid", 200), item("b-newest", 400)]),
    ]);
    let (status, headers, body) = call("GET", &path, None, extractor).await;
    assert_eq!(status, StatusCode::OK, "the feed succeeds");
    assert_eq!(
        titles(&serde_json::from_str(&body).expect("the body is JSON")),
        vec!["b-newest", "a-new", "b-mid", "a-old"]
    );
    assert_eq!(
        cache_control(&headers),
        Some("public, s-maxage=120".to_string()),
        "the unauthenticated feed is public"
    );
}

#[tokio::test]
async fn unauthenticated_feed_skips_failing_channel() {
    let path = format!("/feed/unauthenticated?channels={CHANNEL_A},{CHANNEL_B}");
    let extractor =
        feed_extractor_with_failures(&[(CHANNEL_A, vec![item("a-1", 100)])], &[CHANNEL_B]);
    let (status, _headers, body) = call("GET", &path, None, extractor).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "a failing channel does not fail the feed"
    );
    assert_eq!(
        titles(&serde_json::from_str(&body).expect("the body is JSON")),
        vec!["a-1"],
        "the working channel's items are returned"
    );
}

#[tokio::test]
async fn unauthenticated_feed_skips_invalid_ids() {
    let path = format!("/feed/unauthenticated?channels={CHANNEL_A},not-a-channel,{CHANNEL_B}");
    let extractor = feed_extractor(&[
        (CHANNEL_A, vec![item("a-1", 100)]),
        (CHANNEL_B, vec![item("b-1", 200)]),
    ]);
    let (status, _headers, body) = call("GET", &path, None, extractor).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        titles(&serde_json::from_str(&body).expect("the body is JSON")),
        vec!["b-1", "a-1"],
        "the invalid id is skipped"
    );
}

#[tokio::test]
async fn unauthenticated_feed_without_valid_ids_returns_empty_list() {
    let (status, _headers, body) = call(
        "GET",
        "/feed/unauthenticated?channels=garbage",
        None,
        feed_extractor(&[]),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let value: serde_json::Value = serde_json::from_str(&body).expect("the body is JSON");
    assert!(
        value.as_array().expect("an array is returned").is_empty(),
        "no valid channel yields an empty list"
    );
}

#[tokio::test]
async fn unauthenticated_feed_too_many_ids_is_400() {
    let ids = (0..=500)
        .map(|index| format!("UC{:022}", index))
        .collect::<Vec<_>>()
        .join(",");
    let path = format!("/feed/unauthenticated?channels={ids}");
    let (status, _headers, body) = call("GET", &path, None, feed_extractor(&[])).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "501 ids are rejected");
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&body).expect("the body is JSON")["message"]
            .as_str()
            .expect("a message"),
        "Too many channel IDs"
    );
}

#[tokio::test]
async fn unauthenticated_feed_accepts_post_body() {
    let body = json!([CHANNEL_A, CHANNEL_B]).to_string();
    let extractor = feed_extractor(&[
        (CHANNEL_A, vec![item("a-1", 100)]),
        (CHANNEL_B, vec![item("b-1", 200)]),
    ]);
    let (status, _headers, text) =
        call("POST", "/feed/unauthenticated", Some(&body), extractor).await;
    assert_eq!(status, StatusCode::OK, "the POST feed succeeds");
    assert_eq!(
        titles(&serde_json::from_str(&text).expect("the body is JSON")),
        vec!["b-1", "a-1"]
    );
}

#[tokio::test]
async fn unauthenticated_rss_returns_atom_feed() {
    let path = format!("/feed/unauthenticated/rss?channels={CHANNEL_A}");
    let extractor = feed_extractor(&[(CHANNEL_A, vec![item("a-1", 100), item("a-2", 200)])]);
    let (status, headers, body) = call("GET", &path, None, extractor).await;
    assert_eq!(status, StatusCode::OK, "the rss feed succeeds");
    assert_eq!(
        headers
            .get(header::CONTENT_TYPE)
            .expect("a content type is set")
            .to_str()
            .expect("the content type is utf-8"),
        "application/atom+xml"
    );
    assert_eq!(
        cache_control(&headers),
        Some("public, s-maxage=120".to_string()),
        "the unauthenticated rss is public"
    );
    assert!(body.contains("<entry>"));
    assert!(body.contains("<title>Renard feed</title>"));
}

#[tokio::test]
async fn unauthenticated_rss_without_valid_ids_is_400() {
    let (status, _headers, body) = call(
        "GET",
        "/feed/unauthenticated/rss?channels=garbage",
        None,
        feed_extractor(&[]),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&body).expect("the body is JSON")["message"]
            .as_str()
            .expect("a message"),
        "No valid channel IDs provided"
    );
}

#[tokio::test]
async fn feed_without_database_is_404() {
    let (status, _headers, body) =
        call("GET", "/feed?authToken=x", None, feed_extractor(&[])).await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "no database means accounts are disabled"
    );
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&body).expect("the body is JSON")["message"]
            .as_str()
            .expect("a message"),
        "Accounts are not enabled on this instance."
    );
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

/// POSTs /subscribe with the given channel id.
async fn subscribe(
    router: Router,
    token: &str,
    channel_id: &str,
) -> (StatusCode, serde_json::Value) {
    post(
        router,
        "/subscribe",
        &json!({"channelId": channel_id}).to_string(),
        Some(token),
    )
    .await
}

#[tokio::test]
#[ignore = "requires test database"]
async fn feed_requires_token() {
    let test_db = TestDb::new().await;
    let (status, body) =
        common::accounts::get_json(db_app(&test_db, feed_extractor(&[])), "/feed", None).await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "a missing token is rejected"
    );
    assert_eq!(
        body["message"].as_str().expect("a message"),
        "session is a required parameter"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn feed_with_subscriptions_returns_items() {
    let test_db = TestDb::new().await;
    let token = register(db_app(&test_db, feed_extractor(&[])), "alice").await;
    let uploads = &[(CHANNEL_A, vec![item("a-1", 100), item("a-2", 200)])];
    let (status, _value) =
        subscribe(db_app(&test_db, feed_extractor(uploads)), &token, CHANNEL_A).await;
    assert_eq!(status, StatusCode::OK, "the subscribe succeeds");

    let path = format!("/feed?authToken={token}");
    let router = db_app(&test_db, feed_extractor(uploads));
    let request = Request::builder()
        .method("GET")
        .uri(&path)
        .body(axum::body::Body::empty())
        .expect("the request builds");
    let response = router.oneshot(request).await.expect("the request succeeds");
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = to_bytes(response.into_body(), 1 << 20)
        .await
        .expect("the body reads");
    let body: serde_json::Value = serde_json::from_slice(&bytes).expect("the body is JSON");
    assert_eq!(status, StatusCode::OK, "the feed succeeds");
    assert_eq!(
        titles(&body),
        vec!["a-2", "a-1"],
        "the subscribed channel's items are returned newest first"
    );
    assert_eq!(
        cache_control(&headers),
        Some("private, no-store".to_string()),
        "the authenticated feed is private and never stored"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn feed_accepts_authorization_header_as_fallback() {
    let test_db = TestDb::new().await;
    let token = register(db_app(&test_db, feed_extractor(&[])), "alice").await;
    let uploads = &[(CHANNEL_A, vec![item("a-1", 100)])];
    let (status, _value) =
        subscribe(db_app(&test_db, feed_extractor(uploads)), &token, CHANNEL_A).await;
    assert_eq!(status, StatusCode::OK, "the subscribe succeeds");

    // No authToken query param; the Authorization header carries the token.
    let router = db_app(&test_db, feed_extractor(uploads));
    let request = Request::builder()
        .method("GET")
        .uri("/feed")
        .header(header::AUTHORIZATION, &token)
        .body(axum::body::Body::empty())
        .expect("the request builds");
    let response = router.oneshot(request).await.expect("the request succeeds");
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "the header token is accepted"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn feed_rss_authenticated_contains_entries() {
    let test_db = TestDb::new().await;
    let token = register(db_app(&test_db, feed_extractor(&[])), "alice").await;
    let uploads = &[(CHANNEL_A, vec![item("a-1", 100)])];
    let (status, _value) =
        subscribe(db_app(&test_db, feed_extractor(uploads)), &token, CHANNEL_A).await;
    assert_eq!(status, StatusCode::OK, "the subscribe succeeds");

    let path = format!("/feed/rss?authToken={token}");
    let router = db_app(&test_db, feed_extractor(uploads));
    let request = Request::builder()
        .method("GET")
        .uri(&path)
        .body(axum::body::Body::empty())
        .expect("the request builds");
    let response = router.oneshot(request).await.expect("the request succeeds");
    assert_eq!(response.status(), StatusCode::OK, "the rss feed succeeds");
    assert_eq!(
        cache_control(response.headers()),
        Some("private, no-store".to_string()),
        "the authenticated rss feed is private and never stored"
    );
    let bytes = to_bytes(response.into_body(), 4096)
        .await
        .expect("the body reads");
    let body = String::from_utf8_lossy(&bytes).into_owned();
    assert!(body.contains("<entry>"));
    assert!(body.contains("<title>Renard feed for alice</title>"));
    test_db.drop_schema().await;
}

/// Inserts a `channel_feed_state` row marked as refreshed just now and one
/// `feed_items` row per item. Raw SQL: the payloads are built locally from
/// `item(...)` and contain no quotes.
async fn store_channel_feed(test_db: &TestDb, channel_id: &str, items: &[StreamItem]) {
    let db = test_db.db();
    let sql = format!(
        "INSERT INTO channel_feed_state (service, channel_id, last_refresh_at) \
         VALUES ('youtube', '{channel_id}', now())"
    );
    sqlx::query(sqlx::AssertSqlSafe(sql))
        .execute(db.pool())
        .await
        .expect("the state row inserts");
    for (index, item) in items.iter().enumerate() {
        let payload = serde_json::to_string(item)
            .expect("the item serializes")
            .replace('\'', "''");
        let uploaded = item.uploaded;
        let sql = format!(
            "INSERT INTO feed_items (service, channel_id, video_id, uploaded_ms, payload) \
             VALUES ('youtube', '{channel_id}', '{channel_id}-v{index}', {uploaded}, '{payload}')"
        );
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .execute(db.pool())
            .await
            .expect("the item row inserts");
    }
}

/// Backdates the channel's feed state so the read path no longer treats it
/// as refreshed within the last day.
async fn backdate_feed_state(test_db: &TestDb, channel_id: &str, days: i64) {
    let sql = format!(
        "UPDATE channel_feed_state SET last_refresh_at = now() - INTERVAL '{days} days' \
         WHERE channel_id = '{channel_id}'"
    );
    sqlx::query(sqlx::AssertSqlSafe(sql))
        .execute(test_db.db().pool())
        .await
        .expect("the state row backdates");
}

#[tokio::test]
#[ignore = "requires test database"]
async fn feed_serves_stored_items_without_extractor_calls() {
    let test_db = TestDb::new().await;
    store_channel_feed(&test_db, CHANNEL_A, &[item("a-1", 100), item("a-2", 300)]).await;
    store_channel_feed(&test_db, CHANNEL_B, &[item("b-1", 200)]).await;

    let token = register(db_app(&test_db, feed_extractor(&[])), "alice").await;
    let uploads = &[
        (CHANNEL_A, vec![item("s-a", 1)]),
        (CHANNEL_B, vec![item("s-b", 1)]),
    ];
    for channel_id in [CHANNEL_A, CHANNEL_B] {
        let (status, _value) = subscribe(
            db_app(&test_db, feed_extractor(uploads)),
            &token,
            channel_id,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "the subscribe succeeds");
    }

    let (extractor, channel_calls) = feed_extractor_counting(&[]);
    let path = format!("/feed?authToken={token}");
    let (status, body) = common::accounts::get_json(db_app(&test_db, extractor), &path, None).await;
    assert_eq!(status, StatusCode::OK, "the feed succeeds");
    assert_eq!(
        titles(&body),
        vec!["a-2", "b-1", "a-1"],
        "the stored items are served newest first"
    );
    assert_eq!(
        channel_calls.load(Ordering::SeqCst),
        0,
        "no live fetch for recently refreshed channels"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn feed_stale_or_unrefreshed_channel_uses_live_path() {
    let test_db = TestDb::new().await;
    store_channel_feed(&test_db, CHANNEL_A, &[item("a-stored", 100)]).await;
    backdate_feed_state(&test_db, CHANNEL_A, 2).await;
    // CHANNEL_B never refreshed: no channel_feed_state row at all.

    let token = register(db_app(&test_db, feed_extractor(&[])), "alice").await;
    let uploads = &[
        (CHANNEL_A, vec![item("s-a", 1)]),
        (CHANNEL_B, vec![item("s-b", 1)]),
    ];
    for channel_id in [CHANNEL_A, CHANNEL_B] {
        let (status, _value) = subscribe(
            db_app(&test_db, feed_extractor(uploads)),
            &token,
            channel_id,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "the subscribe succeeds");
    }

    let (extractor, channel_calls) = feed_extractor_counting(&[
        (CHANNEL_A, vec![item("a-live", 100)]),
        (CHANNEL_B, vec![item("b-live", 200)]),
    ]);
    let path = format!("/feed?authToken={token}");
    let (status, body) = common::accounts::get_json(db_app(&test_db, extractor), &path, None).await;
    assert_eq!(status, StatusCode::OK, "the feed succeeds");
    assert_eq!(
        titles(&body),
        vec!["b-live", "a-live"],
        "only the live items are served"
    );
    assert_eq!(
        channel_calls.load(Ordering::SeqCst),
        2,
        "both channels fell back to the live path"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn feed_mixed_stored_and_live_channels_merge_in_one_feed() {
    let test_db = TestDb::new().await;
    store_channel_feed(&test_db, CHANNEL_A, &[item("a-1", 100), item("a-2", 300)]).await;
    // CHANNEL_B has no state row, so it is served live.

    let token = register(db_app(&test_db, feed_extractor(&[])), "alice").await;
    let uploads = &[
        (CHANNEL_A, vec![item("s-a", 1)]),
        (CHANNEL_B, vec![item("s-b", 1)]),
    ];
    for channel_id in [CHANNEL_A, CHANNEL_B] {
        let (status, _value) = subscribe(
            db_app(&test_db, feed_extractor(uploads)),
            &token,
            channel_id,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "the subscribe succeeds");
    }

    let (extractor, channel_calls) =
        feed_extractor_counting(&[(CHANNEL_B, vec![item("b-1", 200)])]);
    let path = format!("/feed?authToken={token}");
    let (status, body) = common::accounts::get_json(db_app(&test_db, extractor), &path, None).await;
    assert_eq!(status, StatusCode::OK, "the feed succeeds");
    assert_eq!(
        titles(&body),
        vec!["a-2", "b-1", "a-1"],
        "stored and live items merge newest first"
    );
    assert_eq!(
        channel_calls.load(Ordering::SeqCst),
        1,
        "only the unrefreshed channel is fetched live"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn feed_rss_uses_stored_items_too() {
    let test_db = TestDb::new().await;
    store_channel_feed(&test_db, CHANNEL_A, &[item("stored rss entry", 100)]).await;

    let token = register(db_app(&test_db, feed_extractor(&[])), "alice").await;
    let (status, _value) = subscribe(
        db_app(
            &test_db,
            feed_extractor(&[(CHANNEL_A, vec![item("s-a", 1)])]),
        ),
        &token,
        CHANNEL_A,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the subscribe succeeds");

    let (extractor, channel_calls) = feed_extractor_counting(&[]);
    let path = format!("/feed/rss?authToken={token}");
    let router = db_app(&test_db, extractor);
    let request = Request::builder()
        .method("GET")
        .uri(&path)
        .body(axum::body::Body::empty())
        .expect("the request builds");
    let response = router.oneshot(request).await.expect("the request succeeds");
    assert_eq!(response.status(), StatusCode::OK, "the rss feed succeeds");
    let bytes = to_bytes(response.into_body(), 4096)
        .await
        .expect("the body reads");
    let body = String::from_utf8_lossy(&bytes).into_owned();
    assert!(body.contains("<entry>"), "the rss feed has entries");
    assert!(
        body.contains("stored rss entry"),
        "the stored item appears in the rss feed"
    );
    assert_eq!(channel_calls.load(Ordering::SeqCst), 0, "no live fetch");
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn feed_unauthenticated_ignores_stored_items() {
    let test_db = TestDb::new().await;
    store_channel_feed(&test_db, CHANNEL_A, &[item("a-stored", 100)]).await;

    let (extractor, channel_calls) =
        feed_extractor_counting(&[(CHANNEL_A, vec![item("a-live", 100)])]);
    let path = format!("/feed/unauthenticated?channels={CHANNEL_A}");
    let (status, _headers, body) = call("GET", &path, None, extractor).await;
    assert_eq!(status, StatusCode::OK, "the feed succeeds");
    assert_eq!(
        titles(&serde_json::from_str(&body).expect("the body is JSON")),
        vec!["a-live"],
        "the unauthenticated feed is live-only"
    );
    assert_eq!(
        channel_calls.load(Ordering::SeqCst),
        1,
        "the channel is fetched live"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn feed_unauthenticated_with_a_database_serves_fresh_stored_channels() {
    let test_db = TestDb::new().await;
    store_channel_feed(&test_db, CHANNEL_A, &[item("a-stored", 300)]).await;
    // CHANNEL_B has no state row, so it is fetched live.

    let (extractor, channel_calls) = feed_extractor_counting(&[
        (CHANNEL_A, vec![item("a-live", 300)]),
        (CHANNEL_B, vec![item("b-live", 200)]),
    ]);
    let path = format!("/feed/unauthenticated?channels={CHANNEL_A},{CHANNEL_B}");
    let (status, body) = common::accounts::get_json(db_app(&test_db, extractor), &path, None).await;
    assert_eq!(status, StatusCode::OK, "the feed succeeds");
    assert_eq!(
        titles(&body),
        vec!["a-stored", "b-live"],
        "the fresh channel comes from the store, the other one live"
    );
    assert_eq!(
        channel_calls.load(Ordering::SeqCst),
        1,
        "only the channel without a fresh stored feed is fetched live"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn stored_channel_items_chunks_over_500_subscriptions() {
    let test_db = TestDb::new().await;
    let token = register(db_app(&test_db, feed_extractor(&[])), "alice").await;
    for index in 0..600 {
        let channel_id = format!("UC{:022}", index);
        store_channel_feed(
            &test_db,
            &channel_id,
            &[item(&format!("v-{index}"), 1000 + index)],
        )
        .await;
        let (status, _value) =
            subscribe(db_app(&test_db, feed_extractor(&[])), &token, &channel_id).await;
        assert_eq!(status, StatusCode::OK, "the subscribe succeeds");
    }

    let (extractor, channel_calls) = feed_extractor_counting(&[]);
    let path = format!("/feed?authToken={token}");
    let request = Request::builder()
        .method("GET")
        .uri(&path)
        .body(axum::body::Body::empty())
        .expect("the request builds");
    let response = db_app(&test_db, extractor)
        .oneshot(request)
        .await
        .expect("the request succeeds");
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1 << 20)
        .await
        .expect("the body reads");
    let body: serde_json::Value = serde_json::from_slice(&bytes).expect("the body is JSON");
    assert_eq!(status, StatusCode::OK, "the feed succeeds");
    let mut served: Vec<String> = titles(&body)
        .into_iter()
        .map(|title| title.to_string())
        .collect();
    served.sort();
    let mut expected: Vec<String> = (100..600).map(|index| format!("v-{index}")).collect();
    expected.sort();
    assert_eq!(
        served, expected,
        "the newest 500 of the 600 stored items reach the feed, so every chunk past the 500-id cap was served from the store"
    );
    assert_eq!(
        channel_calls.load(Ordering::SeqCst),
        0,
        "no live fetch for recently refreshed channels"
    );
    test_db.drop_schema().await;
}

/// Sends `method path` with an optional raw `Authorization` value; the
/// status, headers and body text.
async fn send(
    router: Router,
    method: &str,
    path: &str,
    authorization: Option<&str>,
) -> (StatusCode, HeaderMap, String) {
    let mut builder = Request::builder().method(method).uri(path);
    if let Some(value) = authorization {
        builder = builder.header(header::AUTHORIZATION, value);
    }
    let request = builder
        .body(axum::body::Body::empty())
        .expect("the request builds");
    let response = router.oneshot(request).await.expect("the request succeeds");
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = to_bytes(response.into_body(), 1 << 20)
        .await
        .expect("the body reads");
    (
        status,
        headers,
        String::from_utf8_lossy(&bytes).into_owned(),
    )
}

/// Makes a feed token for the session `token` through `/x/feed-token`.
async fn make_feed_token(test_db: &TestDb, token: &str) -> serde_json::Value {
    let (status, headers, body) = send(
        db_app(test_db, feed_extractor(&[])),
        "POST",
        "/x/feed-token",
        Some(token),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "the feed token is made: {body}"
    );
    assert_eq!(
        cache_control(&headers),
        Some("private, no-store".to_string()),
        "the token answer is per-user"
    );
    serde_json::from_str(&body).expect("the body is JSON")
}

#[tokio::test]
#[ignore = "requires test database"]
async fn feed_token_opens_the_rss_feed() {
    let test_db = TestDb::new().await;
    let token = register(db_app(&test_db, feed_extractor(&[])), "alice").await;
    let uploads = &[(CHANNEL_A, vec![item("a-1", 100)])];
    let (status, _value) =
        subscribe(db_app(&test_db, feed_extractor(uploads)), &token, CHANNEL_A).await;
    assert_eq!(status, StatusCode::OK, "the subscribe succeeds");

    let made = make_feed_token(&test_db, &token).await;
    let feed_token = made["token"].as_str().expect("a token");
    assert!(feed_token.starts_with("rft_"), "a feed token: {made}");
    assert_ne!(feed_token, token, "not the session token");
    assert!(
        made["url"]
            .as_str()
            .expect("a url")
            .ends_with(&format!("/feed/rss?authToken={feed_token}")),
        "the url carries the feed token: {made}"
    );
    assert!(made["createdAt"].is_i64(), "createdAt in ms: {made}");

    let path = format!("/feed/rss?authToken={feed_token}");
    let (status, headers, body) = send(
        db_app(&test_db, feed_extractor(uploads)),
        "GET",
        &path,
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "the feed token opens the feed: {body}"
    );
    assert!(body.contains("<entry>"), "{body}");
    assert!(
        body.contains("<title>Renard feed for alice</title>"),
        "{body}"
    );
    assert_eq!(
        cache_control(&headers),
        Some("private, no-store".to_string()),
        "the feed stays private"
    );

    // The session token keeps working there (LibreTube's form).
    let path = format!("/feed/rss?authToken={token}");
    let (status, _, _) = send(
        db_app(&test_db, feed_extractor(uploads)),
        "GET",
        &path,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the session token still opens it");
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn feed_token_opens_nothing_but_the_rss_feed() {
    let test_db = TestDb::new().await;
    let token = register(db_app(&test_db, feed_extractor(&[])), "alice").await;
    let made = make_feed_token(&test_db, &token).await;
    let feed_token = made["token"].as_str().expect("a token").to_owned();

    let json_feed = format!("/feed?authToken={feed_token}");
    let attempts = [
        ("GET", json_feed.as_str()),
        ("GET", "/subscriptions"),
        ("GET", "/user/playlists"),
        ("GET", "/x/feed"),
        ("GET", "/x/history"),
        ("GET", "/x/feed-token"),
        ("POST", "/x/feed-token"),
        ("DELETE", "/x/feed-token"),
    ];
    for (method, path) in attempts {
        let auth = (!path.contains("authToken=")).then_some(feed_token.as_str());
        let (status, _, body) =
            send(db_app(&test_db, feed_extractor(&[])), method, path, auth).await;
        assert_eq!(
            status,
            StatusCode::UNAUTHORIZED,
            "{method} {path} refuses the feed token: {body}"
        );
    }
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn feed_token_status_rotation_and_removal() {
    let test_db = TestDb::new().await;
    let token = register(db_app(&test_db, feed_extractor(&[])), "alice").await;
    let uploads = &[(CHANNEL_A, vec![item("a-1", 100)])];
    let (status, _value) =
        subscribe(db_app(&test_db, feed_extractor(uploads)), &token, CHANNEL_A).await;
    assert_eq!(status, StatusCode::OK, "the subscribe succeeds");

    let (status, headers, body) = send(
        db_app(&test_db, feed_extractor(&[])),
        "GET",
        "/x/feed-token",
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let value: serde_json::Value = serde_json::from_str(&body).expect("JSON");
    assert_eq!(value, json!({"exists": false, "createdAt": null}));
    assert_eq!(
        cache_control(&headers),
        Some("private, no-store".to_string()),
        "the status is per-user"
    );

    let first = make_feed_token(&test_db, &token).await;
    let second = make_feed_token(&test_db, &token).await;
    let old = first["token"].as_str().expect("a token");
    let new = second["token"].as_str().expect("a token");
    assert_ne!(old, new, "a new token each time");

    let (status, _, body) = send(
        db_app(&test_db, feed_extractor(&[])),
        "GET",
        "/x/feed-token",
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let value: serde_json::Value = serde_json::from_str(&body).expect("JSON");
    assert_eq!(value["exists"], true, "{value}");
    assert_eq!(value["createdAt"], second["createdAt"], "{value}");
    assert!(
        value.get("token").is_none(),
        "the token is never shown again"
    );

    let rss = |feed_token: &str| format!("/feed/rss?authToken={feed_token}");
    let (status, _, _) = send(
        db_app(&test_db, feed_extractor(uploads)),
        "GET",
        &rss(old),
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "the replaced token is dead"
    );
    let (status, _, _) = send(
        db_app(&test_db, feed_extractor(uploads)),
        "GET",
        &rss(new),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the new token works");

    let (status, headers, _) = send(
        db_app(&test_db, feed_extractor(&[])),
        "DELETE",
        "/x/feed-token",
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "removed");
    assert_eq!(
        cache_control(&headers),
        Some("private, no-store".to_string()),
        "the removal answer is per-user"
    );
    let (status, _, _) = send(
        db_app(&test_db, feed_extractor(uploads)),
        "GET",
        &rss(new),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "a removed token is dead");
    test_db.drop_schema().await;
}

#[tokio::test]
async fn feed_token_route_without_database_is_404() {
    let (status, _, body) = call("GET", "/x/feed-token", None, feed_extractor(&[])).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
}
