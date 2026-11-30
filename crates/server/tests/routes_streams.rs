//! Streams route tests.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::body::to_bytes;
use axum::http::StatusCode;
use common::{
    StreamsStubExtractor, get, get_json_with_relay_and_extractor, ryd_config, ryd_server, serve,
};
use relay::RelayConfig;

#[tokio::test]
async fn streams_rejects_an_invalid_video_id() {
    let response = get("/streams/notanid").await;
    assert_eq!(
        response.status(),
        StatusCode::BAD_REQUEST,
        "an invalid video ID is rejected with 400"
    );
    let body = to_bytes(response.into_body(), 4096)
        .await
        .expect("body reads");
    let value: serde_json::Value = serde_json::from_slice(&body).expect("the body is JSON");
    assert!(
        value.get("error").is_some(),
        "the error body carries the short kind"
    );
    assert!(
        value.get("message").is_some(),
        "the error body carries the human message"
    );
}

#[tokio::test]
async fn streams_fills_missing_dislikes_from_ryd_rating() {
    let hits = Arc::new(AtomicUsize::new(0));
    let ryd = serve(ryd_server(4.0, Arc::clone(&hits))).await;
    let config = ryd_config(&ryd);
    let extractor = StreamsStubExtractor {
        likes: 1000,
        dislikes: -1,
    };

    let (status, value) =
        get_json_with_relay_and_extractor("/streams/dQw4w9WgXcQ", config, extractor).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        value.get("dislikes").and_then(serde_json::Value::as_i64),
        Some(333),
        "RYD rating 4.0 with 1000 likes gives 333 estimated dislikes"
    );
    assert_eq!(hits.load(Ordering::SeqCst), 1, "exactly one RYD request");
}

#[tokio::test]
async fn streams_does_not_call_ryd_when_dislikes_are_known() {
    let hits = Arc::new(AtomicUsize::new(0));
    let ryd = serve(ryd_server(4.0, Arc::clone(&hits))).await;
    let config = ryd_config(&ryd);
    let extractor = StreamsStubExtractor {
        likes: 1000,
        dislikes: 7,
    };

    let (status, value) =
        get_json_with_relay_and_extractor("/streams/dQw4w9WgXcQ", config, extractor).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        value.get("dislikes").and_then(serde_json::Value::as_i64),
        Some(7),
        "a known dislike count is unchanged"
    );
    assert_eq!(
        hits.load(Ordering::SeqCst),
        0,
        "no RYD request when dislikes are already known"
    );
}

#[tokio::test]
async fn streams_ryd_down_does_not_fail_the_route() {
    // Port 9 (discard) is almost certainly not listening.
    let config = ryd_config("http://127.0.0.1:9");
    let extractor = StreamsStubExtractor {
        likes: 1000,
        dislikes: -1,
    };

    let (status, value) =
        get_json_with_relay_and_extractor("/streams/dQw4w9WgXcQ", config, extractor).await;

    assert_eq!(
        status,
        StatusCode::OK,
        "the route still succeeds when RYD is unreachable"
    );
    assert_eq!(
        value.get("dislikes").and_then(serde_json::Value::as_i64),
        Some(-1),
        "dislikes stay at -1 when RYD is unreachable"
    );
}

#[tokio::test]
async fn streams_ryd_disabled_does_not_make_a_request() {
    let hits = Arc::new(AtomicUsize::new(0));
    let ryd = serve(ryd_server(4.0, Arc::clone(&hits))).await;
    let mut config = ryd_config(&ryd);
    config.ryd_enabled = false;
    let extractor = StreamsStubExtractor {
        likes: 1000,
        dislikes: -1,
    };

    let (status, value) =
        get_json_with_relay_and_extractor("/streams/dQw4w9WgXcQ", config, extractor).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        value.get("dislikes").and_then(serde_json::Value::as_i64),
        Some(-1),
        "dislikes stay at -1 when RYD is disabled"
    );
    assert_eq!(
        hits.load(Ordering::SeqCst),
        0,
        "no RYD request when disabled"
    );
}

#[tokio::test]
async fn streams_response_never_leaks_sabr_inputs() {
    // The stub extractor always fills the SABR inputs (and per-format
    // metadata) into the returned `Streams`; none of it may reach clients.
    let extractor = StreamsStubExtractor {
        likes: 1,
        dislikes: -1,
    };

    let (status, value) = get_json_with_relay_and_extractor(
        "/streams/dQw4w9WgXcQ",
        RelayConfig::default(),
        extractor,
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    let body = value.to_string();
    for secret in [
        "serverAbrStreamingUrl",
        "videoPlaybackUstreamerConfig",
        "sabr.example.invalid",
        "REDACTED-videoPlaybackUstreamerConfig",
        "1766955925572207",
        "lang:en-0",
    ] {
        assert!(!body.contains(secret), "the /streams body leaks {secret}");
    }
    assert_eq!(
        value
            .get("audioStreams")
            .and_then(serde_json::Value::as_array)
            .map(Vec::len),
        Some(1),
        "the stub audio stream is still served"
    );
}
