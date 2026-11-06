//! Router tests: `/healthcheck`, `/config`, `/streams`, the search routes and
//! the proxy under `/proxy`.

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use extractor::ExtractError;
use extractor::Extractor;
use model::channel::{Channel, ChannelTabPage, StreamsPage};
use model::playlist::Playlist;
use model::search::{SearchFilter, SearchResult};
use model::streams::Streams;
use model::video_id::VideoId;
use server::app::app;
use server::server_config::ServerConfig;
use tower::ServiceExt;

/// An extractor that returns `NotFound` for every video, so the `/streams`
/// route tests need no network and no data directory.
struct StubExtractor;

impl Extractor for StubExtractor {
    async fn streams(&self, _video_id: &VideoId) -> Result<Streams, ExtractError> {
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

async fn get(path: &str) -> axum::http::Response<Body> {
    let router = app(
        &ServerConfig::default(),
        reqwest::Client::new(),
        StubExtractor,
    );
    router
        .oneshot(
            Request::builder()
                .uri(path)
                .body(Body::empty())
                .expect("request builds"),
        )
        .await
        .expect("request succeeds")
}

#[tokio::test]
async fn healthcheck_returns_ok() {
    let response = get("/healthcheck").await;
    assert_eq!(response.status(), StatusCode::OK, "healthcheck returns 200");
    let body = to_bytes(response.into_body(), 1024)
        .await
        .expect("body reads");
    assert_eq!(body, "OK", "healthcheck body is OK");
}

#[tokio::test]
async fn config_returns_the_proxy_base() {
    let response = get("/config").await;
    assert_eq!(response.status(), StatusCode::OK, "/config returns 200");
    assert_eq!(
        response.headers().get(header::CONTENT_TYPE),
        Some(&header::HeaderValue::from_static("application/json")),
        "the response is JSON"
    );
    let body = to_bytes(response.into_body(), 4096)
        .await
        .expect("body reads");
    let value: serde_json::Value = serde_json::from_slice(&body).expect("the body is JSON");
    assert_eq!(
        value.get("imageProxyUrl"),
        Some(&serde_json::Value::String(
            "http://127.0.0.1:8080/proxy".to_string()
        )),
        "imageProxyUrl is the default public URL's proxy base"
    );
}

#[tokio::test]
async fn streams_rejects_an_invalid_video_id() {
    let response = get("/streams/notanid").await;
    assert_eq!(
        response.status(),
        StatusCode::BAD_REQUEST,
        "an invalid video ID is rejected with 400"
    );
    let body = to_bytes(response.into_body(), 4096)
        .await
        .expect("body reads");
    let value: serde_json::Value = serde_json::from_slice(&body).expect("the body is JSON");
    assert!(
        value.get("error").is_some(),
        "the error body carries the short kind"
    );
    assert!(
        value.get("message").is_some(),
        "the error body carries the human message"
    );
}

#[tokio::test]
async fn channel_rejects_an_invalid_channel_id() {
    let (status, value) = get_json("/channel/notanid").await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "an invalid channel ID is rejected with 400"
    );
    assert_eq!(
        value["message"], "invalid channel id",
        "the message matches Piped"
    );
}

#[tokio::test]
async fn channel_nextpage_requires_nextpage() {
    let (status, value) = get_json("/nextpage/channel/UCuAXFkgsw1L7xaCfnd5JJOw").await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "missing nextpage is rejected with 400"
    );
    assert_eq!(
        value["message"], "nextpage is a required parameter",
        "the message matches Piped"
    );
}

#[tokio::test]
async fn channel_tabs_require_data() {
    let (status, value) = get_json("/channels/tabs").await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "missing data is rejected with 400"
    );
    assert_eq!(
        value["message"], "data is a required parameter",
        "the message matches Piped"
    );
}

/// Sends `get` and parses the JSON body into a value, keeping the status.
async fn get_json(path: &str) -> (StatusCode, serde_json::Value) {
    let response = get(path).await;
    let status = response.status();
    let body = to_bytes(response.into_body(), 4096)
        .await
        .expect("body reads");
    let value: serde_json::Value = serde_json::from_slice(&body).expect("the body is JSON");
    (status, value)
}

#[tokio::test]
async fn search_requires_query_and_filter() {
    let (status, value) = get_json("/search").await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "missing q and filter are rejected with 400"
    );
    assert_eq!(
        value["message"], "query and filter are required parameters",
        "the message matches Piped"
    );
}

#[tokio::test]
async fn search_rejects_an_unknown_filter() {
    let (status, value) = get_json("/search?q=a&filter=nope").await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "an unknown filter is rejected with 400"
    );
    assert_eq!(
        value["message"], "invalid filter",
        "the message matches Piped"
    );
}

#[tokio::test]
async fn suggestions_rejects_a_query_longer_than_100_chars() {
    let path = format!("/suggestions?query={}", "a".repeat(101));
    let (status, value) = get_json(&path).await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "a 101-char query is rejected with 400"
    );
    assert_eq!(
        value["message"], "query is too long",
        "the message matches Piped"
    );
}

#[tokio::test]
async fn nextpage_search_requires_nextpage() {
    let (status, value) = get_json("/nextpage/search?q=a").await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "missing nextpage is rejected with 400"
    );
    assert_eq!(
        value["message"], "query and nextpage are required parameter",
        "the message matches Piped"
    );
}

#[tokio::test]
async fn proxy_rejects_non_video_host_without_network() {
    let response = get("/proxy/videoplayback?host=i.ytimg.com").await;
    assert_eq!(
        response.status(),
        StatusCode::BAD_REQUEST,
        "image host is rejected before any network access"
    );
}

#[tokio::test]
async fn proxy_lives_only_under_proxy_prefix() {
    let response = get("/videoplayback?host=i.ytimg.com").await;
    assert_eq!(
        response.status(),
        StatusCode::NOT_FOUND,
        "without the /proxy prefix the route does not exist"
    );
}

#[tokio::test]
#[ignore = "requires network access to YouTube"]
async fn live_image_under_proxy_prefix() {
    let response = get("/proxy/vi/dQw4w9WgXcQ/hqdefault.jpg?host=i.ytimg.com").await;
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "image under /proxy is 200"
    );
    let content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .expect("content-type present")
        .to_str()
        .expect("content-type is utf-8");
    assert!(
        content_type.starts_with("image/"),
        "content type is an image, got {content_type}"
    );
}
