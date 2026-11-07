//! Channel route tests.

mod common;

use axum::http::StatusCode;
use common::get_json;

#[tokio::test]
async fn channel_rejects_an_invalid_channel_id() {
    let (status, value) = get_json("/channel/notanid").await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "an invalid channel ID is rejected with 400"
    );
    assert_eq!(
        value["message"], "invalid channel id",
        "the message matches Piped"
    );
}

#[tokio::test]
async fn channel_nextpage_requires_nextpage() {
    let (status, value) = get_json("/nextpage/channel/UCuAXFkgsw1L7xaCfnd5JJOw").await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "missing nextpage is rejected with 400"
    );
    assert_eq!(
        value["message"], "nextpage is a required parameter",
        "the message matches Piped"
    );
}

#[tokio::test]
async fn channel_tabs_require_data() {
    let (status, value) = get_json("/channels/tabs").await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "missing data is rejected with 400"
    );
    assert_eq!(
        value["message"], "data is a required parameter",
        "the message matches Piped"
    );
}
