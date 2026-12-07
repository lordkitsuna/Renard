//! Route tests for `GET /x/transcript/{videoId}` (Phase 7.5): error codes
//! with the stub extractor, and a live read of a real caption track.

mod common;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use relay::RelayConfig;
use server::app::app;
use server::server_config::ServerConfig;
use tower::ServiceExt;

async fn get(router: Router, uri: &str) -> (StatusCode, Option<String>, String) {
    let response = router
        .oneshot(
            Request::builder()
                .uri(uri)
                .body(Body::empty())
                .expect("request builds"),
        )
        .await
        .expect("request succeeds");
    let status = response.status();
    let cache = response
        .headers()
        .get(header::CACHE_CONTROL)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let bytes = to_bytes(response.into_body(), 8 * 1024 * 1024)
        .await
        .expect("body reads");
    (status, cache, String::from_utf8_lossy(&bytes).into_owned())
}

fn stub_app() -> Router {
    app(
        &ServerConfig::default(),
        common::StubExtractor,
        RelayConfig::default(),
    )
}

#[tokio::test]
async fn malformed_ids_are_400() {
    let (status, _, body) = get(stub_app(), "/x/transcript/bad").await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
}

#[tokio::test]
async fn unknown_videos_are_404() {
    let (status, _, _) = get(stub_app(), "/x/transcript/dQw4w9WgXcQ").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn videos_without_captions_are_404() {
    let path = format!("/x/transcript/{}", common::WATCHABLE_VIDEO);
    let (status, _, body) = get(stub_app(), &path).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(body.contains("no transcript"), "{body}");
}

/// Live: a well-known video with human English captions reads as a
/// transcript with timed lines.
#[tokio::test]
#[ignore = "requires network access to YouTube"]
async fn net_transcript_reads_a_real_caption_track() {
    let storage_dir =
        std::env::temp_dir().join(format!("rustpiped-transcript-{}", std::process::id()));
    let extractor =
        extractor::RustyPipeExtractor::new(&storage_dir).expect("the extractor is created");
    let router = app(&ServerConfig::default(), extractor, RelayConfig::default());
    let (status, cache, body) = get(router, "/x/transcript/dQw4w9WgXcQ").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(cache.as_deref(), Some("public, max-age=3600"));
    let value: serde_json::Value = serde_json::from_str(&body).expect("JSON");
    assert!(
        value["track"]["code"]
            .as_str()
            .is_some_and(|code| code.starts_with("en")),
        "an English track: {}",
        value["track"]
    );
    let cues = value["cues"].as_array().expect("cues");
    assert!(cues.len() > 20, "many lines: {}", cues.len());
    assert!(
        cues.iter().any(|cue| cue["text"]
            .as_str()
            .is_some_and(|text| text.to_lowercase().contains("never gonna"))),
        "the lyrics are there"
    );
    assert!(cues[0]["startMs"].is_u64() && cues[0]["endMs"].is_u64());
}
