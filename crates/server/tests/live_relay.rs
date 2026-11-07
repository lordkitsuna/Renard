//! Live relay tests: hit the real SponsorBlock/DeArrow servers.
//!
//! Ignored by default; run them with `cargo test -- --ignored`.

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use extractor::ExtractError;
use extractor::Extractor;
use model::channel::{Channel, ChannelTabPage, StreamsPage};
use model::comments::CommentsPage;
use model::music_search::MusicSearchKind;
use model::playlist::Playlist;
use model::search::{SearchFilter, SearchResult};
use model::streams::Streams;
use model::video_id::VideoId;
use relay::RelayConfig;
use server::app::app;
use server::server_config::ServerConfig;
use tower::ServiceExt;

/// An extractor that returns `NotFound` for every video; the relay routes
/// never call it.
struct StubExtractor;

impl Extractor for StubExtractor {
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
        Err(ExtractError::NotFound)
    }

    async fn music_search(
        &self,
        _query: &str,
        _kind: MusicSearchKind,
    ) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn music_search_next(&self, _nextpage: &str) -> Result<SearchResult, ExtractError> {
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

async fn get_json(path: &str) -> (StatusCode, serde_json::Value) {
    let router = app(
        &ServerConfig::default(),
        reqwest::Client::new(),
        StubExtractor,
        RelayConfig::default(),
    );
    let response = router
        .oneshot(
            Request::builder()
                .uri(path)
                .body(Body::empty())
                .expect("request builds"),
        )
        .await
        .expect("request succeeds");
    let status = response.status();
    let body = to_bytes(response.into_body(), 1_000_000)
        .await
        .expect("body reads");
    let value: serde_json::Value = serde_json::from_slice(&body).expect("the body is JSON");
    (status, value)
}

#[tokio::test]
#[ignore = "requires network access to the relay servers"]
async fn live_sponsors_returns_a_json_object() {
    // category=["sponsor","intro","outro","selfpromo","interaction","music_offtopic"]
    let (status, value) = get_json(
        "/sponsors/dQw4w9WgXcQ?category=%5B%22sponsor%22%2C%22intro%22%2C%22outro%22%2C%22selfpromo%22%2C%22interaction%22%2C%22music_offtopic%22%5D",
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "the live sponsor query returns 200: {value}"
    );
    assert!(value.is_object(), "the body is a JSON object: {value}");
}

#[tokio::test]
#[ignore = "requires network access to the relay servers"]
async fn live_dearrow_returns_titles_and_thumbnails() {
    let (status, value) = get_json("/dearrow?videoIds=dQw4w9WgXcQ").await;
    assert_eq!(status, StatusCode::OK, "the live dearrow query returns 200");
    let object = &value["dQw4w9WgXcQ"];
    assert!(
        object.get("titles").is_some_and(|titles| titles.is_array()),
        "the object has a titles array: {value}"
    );
    assert!(
        object
            .get("thumbnails")
            .is_some_and(|thumbnails| thumbnails.is_array()),
        "the object has a thumbnails array: {value}"
    );
}
