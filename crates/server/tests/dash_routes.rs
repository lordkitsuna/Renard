//! Route tests for the server-generated DASH manifest endpoint
//! `GET /x/dash/{videoId}.mpd` (phase 5d-2a): content type and caching,
//! validation and error paths, and proxied media URLs.

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Request, StatusCode, header};
use extractor::ExtractError;
use extractor::Extractor;
use model::channel::{Channel, ChannelTabPage, StreamsPage};
use model::comments::CommentsPage;
use model::music_search::MusicSearchKind;
use model::playlist::Playlist;
use model::search::{SearchFilter, SearchResult};
use model::streams::{PipedStream, Streams};
use model::video_id::VideoId;
use relay::RelayConfig;
use server::app::app;
use server::server_config::ServerConfig;
use tower::ServiceExt;

const ID: &str = "aaaaaaaaaaa";
const ID_NOT_FOUND: &str = "bbbbbbbbbbb";
const ID_THROTTLED: &str = "ccccccccccc";
const ID_LIVE: &str = "ddddddddddd";
const ID_NO_ADAPTIVE: &str = "eeeeeeeeeee";

/// The DASH double: `[ID]` has adaptive video and audio streams,
/// `[ID_LIVE]` is a live stream, `[ID_NO_ADAPTIVE]` only muxed streams,
/// `[ID_THROTTLED]` fails with a throttle and the rest are missing.
struct DashTestExtractor;

impl Extractor for DashTestExtractor {
    async fn streams(&self, video_id: &VideoId) -> Result<Streams, ExtractError> {
        match video_id.as_str() {
            ID => Ok(streams()),
            ID_LIVE => Ok(Streams {
                livestream: true,
                ..streams()
            }),
            ID_NO_ADAPTIVE => Ok(Streams {
                video_streams: vec![muxed()],
                audio_streams: vec![],
                ..streams()
            }),
            ID_THROTTLED => Err(ExtractError::Throttled),
            _ => Err(ExtractError::NotFound),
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

/// One video-only adaptive stream with a raw upstream URL.
fn video_stream(itag: i32, bitrate: i32) -> PipedStream {
    PipedStream {
        url: Some(format!("https://www.youtube.com/videoplayback?itag={itag}")),
        mime_type: Some("video/mp4".into()),
        codec: Some("avc1.640028".into()),
        video_only: true,
        itag,
        bitrate,
        init_start: 0,
        init_end: 999,
        index_start: 1000,
        index_end: 2000,
        width: 1280,
        height: 720,
        fps: 30,
        ..Default::default()
    }
}

/// One audio-only adaptive stream with a raw upstream URL.
fn audio_stream(itag: i32) -> PipedStream {
    PipedStream {
        url: Some(format!("https://www.youtube.com/videoplayback?itag={itag}")),
        mime_type: Some("audio/mp4".into()),
        codec: Some("mp4a.40.2".into()),
        video_only: false,
        itag,
        bitrate: 128_000,
        init_start: 0,
        init_end: 99,
        index_start: 100,
        index_end: 200,
        ..Default::default()
    }
}

/// One muxed stream: usable for the native player, skipped by the MPD.
fn muxed() -> PipedStream {
    PipedStream {
        url: Some("https://www.youtube.com/videoplayback?itag=18".into()),
        mime_type: Some("video/mp4".into()),
        codec: Some("avc1.4d401e".into()),
        video_only: false,
        itag: 18,
        bitrate: 500_000,
        init_start: 0,
        init_end: 99,
        index_start: 100,
        index_end: 200,
        width: 640,
        height: 360,
        fps: 30,
        ..Default::default()
    }
}

/// The streams of the test video: one adaptive video-only stream, one muxed
/// stream and one adaptive audio stream.
fn streams() -> Streams {
    Streams {
        title: Some("Test Video".to_string()),
        duration: 600,
        video_streams: vec![video_stream(137, 2_500_000), muxed()],
        audio_streams: vec![audio_stream(140)],
        ..Streams::default()
    }
}

/// The router of the server with the DASH double and no account database.
fn router() -> Router {
    app(
        &ServerConfig::default(),
        reqwest::Client::new(),
        DashTestExtractor,
        RelayConfig::default(),
    )
}

/// Sends the request to the router with a `Host: localhost` header and
/// returns the status, the response headers and the body text.
async fn send(router: Router, path: &str) -> (StatusCode, HeaderMap, String) {
    let request = Request::builder()
        .method("GET")
        .uri(path)
        .header(header::HOST, "localhost")
        .body(Body::empty())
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

#[tokio::test]
async fn dash_manifest_ok_has_content_type_and_no_store() {
    let (status, headers, body) = send(router(), &format!("/x/dash/{ID}.mpd")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        headers
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok()),
        Some("application/dash+xml")
    );
    assert_eq!(
        headers
            .get(header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok()),
        Some("no-store")
    );
    assert!(body.contains("<MPD"), "the body is an MPD: {body}");
}

#[tokio::test]
async fn dash_manifest_invalid_id_is_400() {
    let (status, _headers, _body) = send(router(), "/x/dash/xxxxxxxxxx!.mpd").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn dash_manifest_not_found_is_404() {
    let (status, _headers, _body) = send(router(), &format!("/x/dash/{ID_NOT_FOUND}.mpd")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn dash_manifest_throttled_is_503() {
    let (status, _headers, _body) = send(router(), &format!("/x/dash/{ID_THROTTLED}.mpd")).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
}

#[tokio::test]
async fn dash_manifest_live_or_no_adaptive_is_404() {
    for id in [ID_LIVE, ID_NO_ADAPTIVE] {
        let (status, _headers, body) = send(router(), &format!("/x/dash/{id}.mpd")).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{id} is a 404");
        assert!(
            body.contains("No DASH streams for this video"),
            "{id} has the friendly body"
        );
    }
}

#[tokio::test]
async fn dash_manifest_urls_point_at_proxy() {
    let base = ServerConfig::default().public_url.proxy_base();
    let (_status, _headers, body) = send(router(), &format!("/x/dash/{ID}.mpd")).await;
    assert!(
        body.contains("/proxy/"),
        "the manifest contains proxied URLs: {body}"
    );
    let doc = roxmltree::Document::parse(&body).expect("well-formed XML");
    let base_urls: Vec<&str> = doc
        .descendants()
        .filter(|node| node.has_tag_name("BaseURL"))
        .filter_map(|node| node.text())
        .collect();
    assert_eq!(base_urls.len(), 2, "video and audio representations");
    for url in &base_urls {
        assert!(url.starts_with(&base), "proxied to {base}: {url}");
    }
    // The proxy appends the upstream host as a `host=` query pair, so only a
    // full raw upstream URL (https scheme) would be a leak.
    assert!(
        !body.contains("https://www.youtube.com"),
        "no raw upstream URL"
    );
}

#[tokio::test]
async fn dash_manifest_urls_never_point_upstream() {
    let base = ServerConfig::default().public_url.proxy_base();
    let (_status, _headers, body) = send(router(), &format!("/x/dash/{ID}.mpd")).await;
    let doc = roxmltree::Document::parse(&body).expect("well-formed XML");
    let base_urls: Vec<&str> = doc
        .descendants()
        .filter(|node| node.has_tag_name("BaseURL"))
        .filter_map(|node| node.text())
        .collect();
    assert!(!base_urls.is_empty(), "the manifest has BaseURLs");
    for url in &base_urls {
        assert!(
            url.starts_with(&base) || url.starts_with("/proxy/"),
            "every BaseURL stays under the proxy: {url}"
        );
    }
    assert!(
        !body.contains("youtube.com/videoplayback"),
        "no raw upstream URL: {body}"
    );
}

#[tokio::test]
async fn existing_streams_route_unchanged() {
    let (status, headers, body) = send(router(), &format!("/streams/{ID}")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        headers
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok()),
        Some("application/json")
    );
    let value: serde_json::Value = serde_json::from_str(&body).expect("the body is JSON");
    assert_eq!(value["title"], "Test Video");
    assert_eq!(
        value["videoStreams"].as_array().map(|list| list.len()),
        Some(2),
        "the muxed stream is still listed"
    );
    assert!(
        value["audioStreams"]
            .as_array()
            .expect("audioStreams")
            .len()
            == 1
    );
}

#[tokio::test]
#[ignore = "requires network access to YouTube"]
async fn live_dash_manifest_has_video_and_audio() {
    let storage_dir =
        std::env::temp_dir().join(format!("rustpiped-live-dash-{}", std::process::id()));
    let extractor =
        extractor::RustyPipeExtractor::new(&storage_dir).expect("the extractor is created");
    let config = ServerConfig::default();
    let router = app(
        &config,
        reqwest::Client::new(),
        extractor,
        RelayConfig::default(),
    );
    let response = router
        .oneshot(
            Request::builder()
                .uri("/x/dash/dQw4w9WgXcQ.mpd")
                .body(Body::empty())
                .expect("request builds"),
        )
        .await
        .expect("request succeeds");
    assert_eq!(response.status(), StatusCode::OK, "the manifest is 200");
    let body = to_bytes(response.into_body(), 1 << 20)
        .await
        .expect("body reads");
    let xml = String::from_utf8_lossy(&body);
    let doc = roxmltree::Document::parse(&xml).expect("well-formed XML");
    let base = config.public_url.proxy_base();
    for content_type in ["video", "audio"] {
        let sets = doc
            .descendants()
            .filter(|node| {
                node.has_tag_name("AdaptationSet")
                    && node.attribute("contentType") == Some(content_type)
            })
            .count();
        assert!(sets >= 1, "a {content_type} AdaptationSet is present");
    }
    let base_urls: Vec<&str> = doc
        .descendants()
        .filter(|node| node.has_tag_name("BaseURL"))
        .filter_map(|node| node.text())
        .collect();
    assert!(!base_urls.is_empty(), "the manifest has BaseURLs");
    for url in &base_urls {
        assert!(url.starts_with(&base), "proxied to {base}: {url}");
    }
    let _ = std::fs::remove_dir_all(&storage_dir);
}
