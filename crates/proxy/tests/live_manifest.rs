//! End-to-end test of the `GET /api/manifest/{*rest}` manifest rewriting
//! (network access required).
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
async fn net_hls_manifest_is_localized() {
    let extractor = RustyPipeExtractor::new(Path::new(".agent-tmp/rp-storage"))
        .expect("rustypipe client builds");
    let video_id = VideoId::try_new("dQw4w9WgXcQ").expect("valid video ID");
    let streams = extractor.streams(&video_id).await.expect("streams fetched");
    let hls = match streams.hls {
        Some(hls) => hls,
        None => {
            let live_id = VideoId::try_new("jfKfPfyJRdk").expect("valid video ID");
            let live_streams = extractor
                .streams(&live_id)
                .await
                .expect("live streams fetched");
            live_streams.hls.expect("live stream has an hls manifest")
        }
    };
    let parsed = Url::parse(&hls).expect("manifest URL parses");
    let host = parsed
        .host_str()
        .expect("manifest URL has a host")
        .to_string();
    let path = parsed.path();
    let query = parsed.query().unwrap_or("");
    let uri = if query.is_empty() {
        format!("{path}?host={host}")
    } else {
        format!("{path}?host={host}&{query}")
    };
    let request = Request::builder()
        .uri(uri)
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
    assert_eq!(response.status(), StatusCode::OK, "manifest fetched");
    let body = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body collects");
    let text = String::from_utf8_lossy(&body);
    let host_occurrences = text.matches("host=").count();
    assert!(
        host_occurrences >= 1,
        "at least one URL localized to the proxy, body: {text}"
    );
    let mut index = 0;
    while let Some(found) = text[index..].find("https://") {
        let start = index + found + "https://".len();
        let candidate = text[start..]
            .split(|c: char| c.is_whitespace() || c == '"' || c == '>')
            .next()
            .unwrap_or("");
        if let Ok(url) = Url::parse(candidate)
            && url
                .host_str()
                .is_some_and(|host| host.ends_with("googlevideo.com"))
        {
            panic!("unlocalized googlevideo URL: {candidate}");
        }
        index = start;
    }

    // Follow the first media URL (a variant playlist or a segment) through
    // the router, and one segment from it.
    let variant_path = text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with('#'))
        .expect("the manifest lists a media URL");
    eprintln!("variant path: {}", prefix40(variant_path));
    let state = ProxyState {
        client: reqwest::Client::new(),
        config: ProxyConfig::default(),
        image_cache: None,
    };
    let variant_response = proxy::router(state)
        .oneshot(
            Request::builder()
                .uri(variant_path)
                .body(Body::empty())
                .expect("valid request"),
        )
        .await
        .expect("router responds");
    assert_eq!(
        variant_response.status(),
        StatusCode::OK,
        "the variant playlist is fetched"
    );
    let variant_body = to_bytes(variant_response.into_body(), usize::MAX)
        .await
        .expect("body collects");
    let variant_text = String::from_utf8_lossy(&variant_body);
    assert!(
        variant_text.contains("#EXTINF"),
        "the variant playlist has durations, body: {variant_text}"
    );
    let segment_path = variant_text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with('#'))
        .expect("the variant playlist lists a segment");
    eprintln!("segment path: {}", prefix40(segment_path));
    let state = ProxyState {
        client: reqwest::Client::new(),
        config: ProxyConfig::default(),
        image_cache: None,
    };
    let segment_response = proxy::router(state)
        .oneshot(
            Request::builder()
                .uri(segment_path)
                .body(Body::empty())
                .expect("valid request"),
        )
        .await
        .expect("router responds");
    assert_eq!(
        segment_response.status(),
        StatusCode::OK,
        "the segment is fetched"
    );
    let content_type = segment_response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("<none>");
    eprintln!("segment content type: {content_type}");
    let segment_body = to_bytes(segment_response.into_body(), usize::MAX)
        .await
        .expect("body collects");
    assert!(!segment_body.is_empty(), "the segment body is non-empty");
}

/// The first 40 characters, for the debug prints above.
fn prefix40(line: &str) -> String {
    line.chars().take(40).collect()
}

#[tokio::test]
async fn non_video_host_is_rejected() {
    let request = Request::builder()
        .uri("/videoplayback?host=i.ytimg.com&x=1")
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
        StatusCode::BAD_REQUEST,
        "non-video hosts are rejected before any upstream request"
    );
}

#[tokio::test]
async fn non_manifest_host_is_rejected() {
    let request = Request::builder()
        .uri("/api/manifest/x?host=i.ytimg.com")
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
        StatusCode::BAD_REQUEST,
        "non-manifest hosts are rejected before any upstream request"
    );
}
