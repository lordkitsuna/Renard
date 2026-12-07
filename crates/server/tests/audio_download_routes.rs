//! Route tests for `GET /x/download/{videoId}/audio` (Phase 7.5): error
//! codes with the stub extractor, and live downloads (a resumed range and a
//! whole file) against YouTube.

mod common;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Request, StatusCode, header};
use relay::RelayConfig;
use server::app::app;
use server::server_config::ServerConfig;
use tower::ServiceExt;

async fn get(router: Router, uri: &str, range: Option<&str>) -> (StatusCode, HeaderMap, Vec<u8>) {
    let mut builder = Request::builder().uri(uri);
    if let Some(range) = range {
        builder = builder.header(header::RANGE, range);
    }
    let response = router
        .oneshot(builder.body(Body::empty()).expect("request builds"))
        .await
        .expect("request succeeds");
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = to_bytes(response.into_body(), 64 * 1024 * 1024)
        .await
        .expect("body reads");
    (status, headers, bytes.to_vec())
}

fn stub_app() -> Router {
    app(
        &ServerConfig::default(),
        common::StubExtractor,
        RelayConfig::default(),
    )
}

#[tokio::test]
async fn bad_ids_and_itags_are_400() {
    let (status, _, _) = get(stub_app(), "/x/download/bad/audio", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let path = format!("/x/download/{}/audio?itag=x", common::WATCHABLE_VIDEO);
    let (status, _, _) = get(stub_app(), &path, None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn unknown_videos_and_missing_audio_are_404() {
    let (status, _, _) = get(stub_app(), "/x/download/dQw4w9WgXcQ/audio", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let path = format!("/x/download/{}/audio", common::WATCHABLE_VIDEO);
    let (status, _, body) = get(stub_app(), &path, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(String::from_utf8_lossy(&body).contains("no downloadable audio"));
}

fn live_app() -> Router {
    let storage_dir =
        std::env::temp_dir().join(format!("rustpiped-audio-dl-{}", std::process::id()));
    let extractor =
        extractor::RustyPipeExtractor::new(&storage_dir).expect("the extractor is created");
    app(&ServerConfig::default(), extractor, RelayConfig::default())
}

/// Live: a resumed download answers 206 with exactly the asked bytes.
#[tokio::test]
#[ignore = "requires network access to YouTube"]
async fn net_audio_download_resumes_a_range() {
    let (status, headers, body) = get(
        live_app(),
        "/x/download/dQw4w9WgXcQ/audio",
        Some("bytes=0-1023"),
    )
    .await;
    assert_eq!(status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(body.len(), 1024);
    assert_eq!(headers[header::CONTENT_LENGTH], "1024");
    let range = headers[header::CONTENT_RANGE].to_str().expect("text");
    assert!(range.starts_with("bytes 0-1023/"), "{range}");
    assert_eq!(headers[header::CONTENT_TYPE], "audio/mp4");
    assert_eq!(&body[4..8], b"ftyp", "an MP4 file starts with its ftyp box");
}

/// Live: the whole default (AAC) stream arrives as an attachment, exactly
/// as long as announced.
#[tokio::test]
#[ignore = "requires network access to YouTube"]
async fn net_audio_download_sends_the_whole_file() {
    let (status, headers, body) = get(live_app(), "/x/download/dQw4w9WgXcQ/audio", None).await;
    assert_eq!(status, StatusCode::OK);
    let length: usize = headers[header::CONTENT_LENGTH]
        .to_str()
        .expect("text")
        .parse()
        .expect("a number");
    assert!(length > 1_000_000, "a few MB of audio: {length}");
    assert_eq!(body.len(), length, "every announced byte arrived");
    let disposition = headers[header::CONTENT_DISPOSITION].to_str().expect("text");
    assert!(
        disposition.starts_with("attachment; filename=\""),
        "{disposition}"
    );
    assert!(disposition.contains(".m4a"), "{disposition}");
    assert_eq!(headers[header::CACHE_CONTROL], "no-store");
}
