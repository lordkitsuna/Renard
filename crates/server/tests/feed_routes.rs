//! Integration tests for the feed routes: /feed, /feed/rss and their
//! unauthenticated variants. The unauthenticated routes need no database;
//! the account routes need the test database and are marked ignored.

mod common;

use std::collections::{HashMap, HashSet};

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
/// `StubExtractor`.
pub struct FeedStubExtractor {
    pub uploads: HashMap<String, Vec<StreamItem>>,
    pub failing: HashSet<String>,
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
    FeedStubExtractor {
        uploads: uploads
            .iter()
            .map(|(channel_id, items)| (channel_id.to_string(), items.clone()))
            .collect(),
        failing: failing
            .iter()
            .map(|channel_id| channel_id.to_string())
            .collect(),
    }
}

/// Sends a request to a router built with `extractor` and returns the status,
/// the headers and the body as text.
async fn call(
    method: &str,
    path: &str,
    body: Option<&str>,
    extractor: FeedStubExtractor,
) -> (StatusCode, HeaderMap, String) {
    let router = app(
        &ServerConfig::default(),
        reqwest::Client::new(),
        extractor,
        RelayConfig::default(),
    );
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
    assert!(body.contains("<title>rustpiped feed</title>"));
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
        reqwest::Client::new(),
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
        Some("private".to_string()),
        "the authenticated feed is private"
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
    let bytes = to_bytes(response.into_body(), 4096)
        .await
        .expect("the body reads");
    let body = String::from_utf8_lossy(&bytes).into_owned();
    assert!(body.contains("<entry>"));
    assert!(body.contains("<title>rustpiped feed for alice</title>"));
    test_db.drop_schema().await;
}
