//! Live test: `/comments/{videoId}` and `/nextpage/comments/{videoId}` with
//! proxied author avatars.

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use extractor::RustyPipeExtractor;
use relay::RelayConfig;
use server::app::app;
use server::server_config::ServerConfig;
use tower::ServiceExt;

const VIDEO: &str = "dQw4w9WgXcQ";

#[tokio::test]
#[ignore = "requires network access to YouTube"]
async fn live_comments_are_proxied_and_page_works() {
    let storage_dir =
        std::env::temp_dir().join(format!("rustpiped-live-comments-{}", std::process::id()));
    let extractor = RustyPipeExtractor::new(&storage_dir).expect("the extractor is created");
    let config = ServerConfig::default();
    let router = app(
        &config,
        reqwest::Client::new(),
        extractor,
        RelayConfig::default(),
    );
    let base = config.public_url.proxy_base();

    // The first page of comments.
    let (status, value) = get(&router, &format!("/comments/{VIDEO}")).await;
    assert_eq!(status, StatusCode::OK, "/comments returns 200");
    let comments = value["comments"].as_array().expect("comments is an array");
    assert!(!comments.is_empty(), "the video has comments");
    for (index, comment) in comments.iter().enumerate() {
        let thumbnail = comment["thumbnail"].as_str().unwrap_or("null");
        assert!(
            thumbnail.is_empty() || thumbnail.starts_with(&base),
            "comment {index} avatar is proxied or absent: {thumbnail}"
        );
    }
    // At least half the comments carry an avatar (non-empty), which the
    // per-comment check above then forces to be proxied; this keeps the loop
    // from passing vacuously if avatars stopped being extracted at all.
    let with_avatar = comments
        .iter()
        .filter(|comment| {
            comment["thumbnail"]
                .as_str()
                .is_some_and(|thumbnail| !thumbnail.is_empty())
        })
        .count();
    assert!(
        with_avatar * 2 >= comments.len(),
        "most comment avatars are present and proxied: {with_avatar}/{} have one",
        comments.len()
    );

    // The next page of comments.
    let nextpage = value["nextpage"]
        .as_str()
        .expect("a nextpage token is present");
    let encoded = url::form_urlencoded::byte_serialize(nextpage.as_bytes()).collect::<String>();
    let (status, value) = get(
        &router,
        &format!("/nextpage/comments/{VIDEO}?nextpage={encoded}"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "/nextpage/comments returns 200");
    let comments = value["comments"].as_array().expect("comments is an array");
    assert!(!comments.is_empty(), "the next page has comments");

    let _ = std::fs::remove_dir_all(&storage_dir);
}

/// Sends a GET through `router` and parses the JSON body into a value,
/// keeping the status.
async fn get(router: &Router, path: &str) -> (StatusCode, serde_json::Value) {
    let response = router
        .clone()
        .oneshot(
            Request::builder()
                .uri(path)
                .body(Body::empty())
                .expect("request builds"),
        )
        .await
        .expect("request succeeds");
    let status = response.status();
    let body = to_bytes(response.into_body(), 1 << 20)
        .await
        .expect("body reads");
    let value: serde_json::Value = serde_json::from_slice(&body).expect("the body is JSON");
    (status, value)
}
