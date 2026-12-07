//! Live: a real video's description renders as markup — line breaks and
//! links — never as escaped HTML tags (12-07; before, the extractor's
//! description HTML was shown as text).

mod common;

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use relay::RelayConfig;
use server::app::app;
use server::server_config::ServerConfig;
use tower::ServiceExt;

#[tokio::test]
#[ignore = "requires network access to YouTube"]
async fn net_watch_description_renders_breaks_and_links() {
    let storage_dir =
        std::env::temp_dir().join(format!("rustpiped-rich-text-{}", std::process::id()));
    let extractor =
        extractor::RustyPipeExtractor::new(&storage_dir).expect("the extractor is created");
    let router = app(&ServerConfig::default(), extractor, RelayConfig::default());
    let response = router
        .oneshot(
            Request::builder()
                .uri("/ui/watch?v=dQw4w9WgXcQ")
                .body(Body::empty())
                .expect("request builds"),
        )
        .await
        .expect("request succeeds");
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = to_bytes(response.into_body(), 4 * 1024 * 1024)
        .await
        .expect("body reads");
    let page = String::from_utf8_lossy(&bytes);
    let start = page.find("class=\"watch-desc\"").expect("a description");
    let description = &page[start..];
    let description = &description[..description.find("</div>").unwrap_or(description.len())];
    assert!(
        !description.contains("&lt;br&gt;"),
        "no escaped breaks: {description}"
    );
    assert!(
        !description.contains("&lt;a "),
        "no escaped links: {description}"
    );
    assert!(
        description.contains("<br>"),
        "line breaks render: {description}"
    );
    assert!(
        description.contains("<a href="),
        "links render: {description}"
    );
}
