//! End-to-end test of the `GET /videoplayback` passthrough (network access
//! required).
//!
//! Run with `cargo test -p proxy -- --ignored`.

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use extractor::Extractor;
use extractor::RustyPipeExtractor;
use model::video_id::VideoId;
use proxy::ProxyConfig;
use proxy::ProxyState;
use std::path::Path;
use tower::ServiceExt;
use url::Url;

#[tokio::test]
#[ignore = "requires network access to YouTube"]
async fn net_videoplayback_range_passthrough() {
    let extractor = RustyPipeExtractor::new(Path::new(".agent-tmp/rp-storage"))
        .expect("rustypipe client builds");
    let video_id = VideoId::try_new("dQw4w9WgXcQ").expect("valid video ID");
    let streams = extractor.streams(&video_id).await.expect("streams fetched");
    let stream = streams
        .audio_streams
        .iter()
        .find(|stream| stream.itag == 140)
        .expect("audio stream itag 140 present");
    let parsed =
        Url::parse(stream.url.as_deref().expect("stream has a URL")).expect("stream URL parses");
    let host = parsed
        .host_str()
        .expect("stream URL has a host")
        .to_string();
    let query = parsed.query().unwrap_or("");

    let uri = format!("/videoplayback?host={host}&{query}");
    let request = Request::builder()
        .uri(uri)
        .header(header::RANGE, "bytes=0-1023")
        .body(Body::empty())
        .expect("valid request");
    let state = ProxyState {
        client: reqwest::Client::new(),
        config: ProxyConfig::default(),
        image_cache: None,
    };
    let response = proxy::router(state)
        .oneshot(request)
        .await
        .expect("router responds");

    assert_eq!(
        response.status(),
        StatusCode::PARTIAL_CONTENT,
        "a range request gets 206 back"
    );
    assert_eq!(
        response.headers().get(header::ACCESS_CONTROL_ALLOW_ORIGIN),
        Some(&header::HeaderValue::from_static("*")),
        "CORS origin is *"
    );
    let content_range = response
        .headers()
        .get(header::CONTENT_RANGE)
        .and_then(|value| value.to_str().ok())
        .expect("the response has a content range");
    assert!(
        content_range.starts_with("bytes 0-1023/"),
        "got {content_range}"
    );
    let content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .expect("the response has a content type");
    assert!(content_type.starts_with("audio/"), "got {content_type}");
    let body = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body collects");
    assert_eq!(body.len(), 1024, "the range returns 1024 bytes");
}
