//! Streams route tests.

mod common;

use axum::body::to_bytes;
use axum::http::StatusCode;
use common::get;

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
