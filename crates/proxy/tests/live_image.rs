//! End-to-end test of the `GET /vi/{*rest}` image passthrough (network
//! access required).
//!
//! Run with `cargo test -p proxy -- --ignored`.

use axum::body::to_bytes;
use axum::http::{Request, StatusCode, header};
use proxy::ProxyConfig;
use proxy::ProxyState;
use tower::ServiceExt;

fn proxy_state() -> ProxyState {
    ProxyState {
        client: reqwest::Client::new(),
        config: ProxyConfig::default(),
    }
}

#[tokio::test]
#[ignore = "requires network access to YouTube"]
async fn image_passthrough() {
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

#[tokio::test]
#[ignore = "requires network access to YouTube"]
async fn non_image_path_is_rejected() {
    let request = Request::get("/etc/passwd?host=i.ytimg.com")
        .body(axum::body::Body::empty())
        .expect("valid request");
    let response = proxy::router(proxy_state())
        .oneshot(request)
        .await
        .expect("router responds");

    assert_eq!(
        response.status(),
        StatusCode::BAD_REQUEST,
        "a non-image path gets 400 back"
    );
}
