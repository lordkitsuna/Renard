//! End-to-end test of the image passthrough (network access required).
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

fn proxy_state() -> ProxyState {
    ProxyState {
        client: reqwest::Client::new(),
        config: ProxyConfig::default(),
        image_cache: None,
    }
}

#[tokio::test]
#[ignore = "requires network access to YouTube"]
async fn net_image_passthrough() {
    let request = Request::get("/vi/dQw4w9WgXcQ/hqdefault.jpg?host=i.ytimg.com")
        .body(axum::body::Body::empty())
        .expect("valid request");
    let response = proxy::router(proxy_state())
        .oneshot(request)
        .await
        .expect("router responds");

    assert_eq!(response.status(), StatusCode::OK, "the image gets 200 back");
    let content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .expect("the response has a content type");
    assert!(content_type.starts_with("image/"), "got {content_type}");
    assert_eq!(
        response.headers().get(header::ACCESS_CONTROL_ALLOW_ORIGIN),
        Some(&header::HeaderValue::from_static("*")),
        "CORS origin is *"
    );
    let body = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body collects");
    assert!(!body.is_empty(), "the image body is non-empty");
}

/// The host check runs before any network call, so this needs no network.
#[tokio::test]
async fn non_image_host_is_rejected() {
    let request = Request::get("/vi/x.jpg?host=rr1---sn-abc.googlevideo.com")
        .body(axum::body::Body::empty())
        .expect("valid request");
    let response = proxy::router(proxy_state())
        .oneshot(request)
        .await
        .expect("router responds");

    assert_eq!(
        response.status(),
        StatusCode::BAD_REQUEST,
        "a non-image host gets 400 back"
    );
}

#[tokio::test]
#[ignore = "requires network access to YouTube"]
async fn net_avatar_passthrough() {
    let extractor = RustyPipeExtractor::new(Path::new(".agent-tmp/rp-storage"))
        .expect("rustypipe client builds");
    let video_id = VideoId::try_new("dQw4w9WgXcQ").expect("valid video ID");
    let streams = extractor.streams(&video_id).await.expect("streams fetched");
    let parsed = Url::parse(
        streams
            .uploader_avatar
            .as_deref()
            .expect("streams have an uploader avatar"),
    )
    .expect("avatar URL parses");
    let host = parsed
        .host_str()
        .expect("avatar URL has a host")
        .to_string();
    let path = parsed.path();
    let query = parsed.query().unwrap_or("");

    let uri = if query.is_empty() {
        format!("{path}?host={host}")
    } else {
        format!("{path}?host={host}&{query}")
    };
    let request = Request::get(uri)
        .body(Body::empty())
        .expect("valid request");
    let response = proxy::router(proxy_state())
        .oneshot(request)
        .await
        .expect("router responds");

    assert_eq!(
        response.status(),
        StatusCode::OK,
        "the avatar gets 200 back"
    );
    let content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .expect("the response has a content type");
    assert!(content_type.starts_with("image/"), "got {content_type}");
}
