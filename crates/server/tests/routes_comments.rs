//! Comments route tests.

mod common;

use std::collections::BTreeSet;

use axum::http::StatusCode;
use common::get_json;
use server::server_config::ServerConfig;

#[tokio::test]
async fn comments_returns_the_comments_page() {
    let (status, value) = get_json("/comments/dQw4w9WgXcQ").await;
    assert_eq!(status, StatusCode::OK, "/comments returns 200");
    let keys = value
        .as_object()
        .expect("the response is a JSON object")
        .keys()
        .cloned()
        .collect::<BTreeSet<_>>();
    let expected = ["commentCount", "comments", "disabled", "nextpage"]
        .map(String::from)
        .into_iter()
        .collect::<BTreeSet<_>>();
    assert_eq!(
        keys, expected,
        "the key set matches Piped's comments response"
    );
    let comments = value["comments"].as_array().expect("comments is an array");
    assert_eq!(comments.len(), 1, "the stub returns one comment");
    let comment = &comments[0];
    let comment_keys = comment
        .as_object()
        .expect("the comment is a JSON object")
        .keys()
        .cloned()
        .collect::<BTreeSet<_>>();
    let expected_comment = [
        "author",
        "channelOwner",
        "commentId",
        "commentText",
        "commentedTime",
        "commentorUrl",
        "creatorReplied",
        "hearted",
        "likeCount",
        "pinned",
        "repliesPage",
        "replyCount",
        "thumbnail",
        "verified",
    ]
    .map(String::from)
    .into_iter()
    .collect::<BTreeSet<_>>();
    assert_eq!(
        comment_keys, expected_comment,
        "the comment key set matches Piped's Comment"
    );
    for key in [
        "author",
        "commentId",
        "commentedTime",
        "commentorUrl",
        "hearted",
        "likeCount",
        "pinned",
        "thumbnail",
        "verified",
        "replyCount",
    ] {
        assert!(
            comment.get(key).is_some_and(|field| !field.is_null()),
            "LibreTube needs {key} non-null"
        );
    }
}

#[tokio::test]
async fn comments_rejects_an_invalid_video_id() {
    let (status, value) = get_json("/comments/notanid").await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "an invalid video ID is rejected with 400"
    );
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
async fn comments_nextpage_requires_nextpage() {
    for path in [
        "/nextpage/comments/dQw4w9WgXcQ",
        "/nextpage/comments/dQw4w9WgXcQ?nextpage=",
    ] {
        let (status, value) = get_json(path).await;
        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "a missing or empty nextpage is rejected with 400: {path}"
        );
        assert_eq!(
            value["message"], "nextpage is a required parameter",
            "the message matches Piped: {path}"
        );
    }
}

#[tokio::test]
async fn comments_nextpage_returns_the_next_page() {
    let (status, value) = get_json("/nextpage/comments/dQw4w9WgXcQ?nextpage=stub-token").await;
    assert_eq!(status, StatusCode::OK, "/nextpage/comments returns 200");
    let comments = value["comments"].as_array().expect("comments is an array");
    assert_eq!(comments.len(), 1, "the stub returns one comment");
    assert_eq!(
        comments[0]["commentId"],
        serde_json::Value::String("comment-2".to_string()),
        "the next page returns the stub's comment"
    );
    assert_eq!(
        value["nextpage"],
        serde_json::Value::Null,
        "the stub has no further page"
    );
}

#[tokio::test]
async fn comments_thumbnails_are_proxied() {
    let base = ServerConfig::default().public_url.proxy_base();
    let (status, value) = get_json("/comments/dQw4w9WgXcQ").await;
    assert_eq!(status, StatusCode::OK, "/comments returns 200");
    let thumbnail = value["comments"][0]["thumbnail"]
        .as_str()
        .expect("the comment has a thumbnail");
    assert!(
        thumbnail.starts_with(&base),
        "the comment author avatar is proxied: {thumbnail}"
    );
    let (_, value) = get_json("/nextpage/comments/dQw4w9WgXcQ?nextpage=stub-token").await;
    let thumbnail = value["comments"][0]["thumbnail"]
        .as_str()
        .expect("the comment has a thumbnail");
    assert!(
        thumbnail.starts_with(&base),
        "the next-page comment author avatar is proxied: {thumbnail}"
    );
}
