//! Router tests: `/healthcheck` and the proxy under `/proxy`.

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use server::app::app;
use server::server_config::ServerConfig;
use tower::ServiceExt;

async fn get(path: &str) -> axum::http::Response<Body> {
    let router = app(&ServerConfig::default(), reqwest::Client::new());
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
