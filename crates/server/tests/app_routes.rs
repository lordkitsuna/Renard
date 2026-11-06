//! Router tests: `/healthcheck`, `/config`, `/streams`, the search routes and
//! the proxy under `/proxy`.

use std::collections::BTreeSet;

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use extractor::ExtractError;
use extractor::Extractor;
use model::channel::{Channel, ChannelTabPage, StreamsPage};
use model::comments::CommentsPage;
use model::playlist::Playlist;
use model::search::ContentItem;
use model::search::{SearchFilter, SearchResult};
use model::streams::{StreamItem, Streams};
use model::video_id::VideoId;
use server::app::app;
use server::server_config::ServerConfig;
use tower::ServiceExt;

/// An extractor that returns `NotFound` for every video, so the `/streams`
/// route tests need no network and no data directory.
struct StubExtractor;

impl Extractor for StubExtractor {
    async fn streams(&self, _video_id: &VideoId) -> Result<Streams, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn comments(&self, _video_id: &VideoId) -> Result<CommentsPage, ExtractError> {
        Ok(stub_comments())
    }

    async fn comments_next(
        &self,
        _video_id: &VideoId,
        _nextpage: &str,
    ) -> Result<CommentsPage, ExtractError> {
        Ok(stub_comments_next())
    }

    async fn search(
        &self,
        _query: &str,
        _filter: SearchFilter,
    ) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn search_next(&self, _token: &str) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn suggestions(&self, _query: &str) -> Result<Vec<String>, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn channel(&self, _id: &str) -> Result<Channel, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn channel_by_name(&self, _name: &str) -> Result<Channel, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn channel_next(&self, _id: &str, _nextpage: &str) -> Result<StreamsPage, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn channel_tab(
        &self,
        _data: &str,
        _nextpage: Option<&str>,
    ) -> Result<ChannelTabPage, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn playlist(&self, _id: &str) -> Result<Playlist, ExtractError> {
        Ok(stub_playlist())
    }

    async fn playlist_next(&self, _id: &str, _nextpage: &str) -> Result<StreamsPage, ExtractError> {
        Ok(stub_playlist_page())
    }
}

/// A small fixed stream with one proxiable https thumbnail.
fn stub_stream(thumbnail: &str) -> ContentItem {
    ContentItem::Stream(StreamItem {
        title: Some("A stub video".to_string()),
        thumbnail: Some(thumbnail.to_string()),
        ..StreamItem::default()
    })
}

/// The small fixed playlist the stub extractor returns for `/playlists`.
fn stub_playlist() -> Playlist {
    Playlist {
        name: Some("A stub playlist".to_string()),
        thumbnail_url: Some("https://i.ytimg.com/vi/abc/hqdefault.jpg".to_string()),
        description: Some("A stub playlist description".to_string()),
        banner_url: None,
        nextpage: Some("stub-nextpage".to_string()),
        uploader: Some("A stub channel".to_string()),
        uploader_url: Some("/channel/UCx5XG1OV2P6uZZ5FSM9Ttw".to_string()),
        uploader_avatar: Some("https://i.ytimg.com/channel/hqdefault.jpg".to_string()),
        videos: 1,
        related_streams: vec![stub_stream("https://i.ytimg.com/vi/abc/hqdefault.jpg")],
    }
}

/// The small fixed page the stub extractor returns for `/nextpage/playlists`.
fn stub_playlist_page() -> StreamsPage {
    StreamsPage {
        nextpage: None,
        related_streams: vec![stub_stream("https://i.ytimg.com/vi/def/hqdefault.jpg")],
    }
}

/// The small fixed comments page the stub extractor returns for `/comments`.
fn stub_comments() -> CommentsPage {
    CommentsPage {
        comments: vec![stub_comment(
            "comment-1",
            "https://i.ytimg.com/avatar/a1.jpg",
        )],
        nextpage: Some("stub-comments-nextpage".to_string()),
        disabled: false,
        comment_count: 1,
    }
}

/// The small fixed comments page the stub extractor returns for `/nextpage/comments`.
fn stub_comments_next() -> CommentsPage {
    CommentsPage {
        comments: vec![stub_comment(
            "comment-2",
            "https://i.ytimg.com/avatar/a2.jpg",
        )],
        nextpage: None,
        disabled: false,
        comment_count: 1,
    }
}

/// One fixed comment with every field LibreTube reads filled.
fn stub_comment(comment_id: &str, thumbnail: &str) -> model::comments::Comment {
    model::comments::Comment {
        author: "A stub author".to_string(),
        thumbnail: thumbnail.to_string(),
        comment_id: comment_id.to_string(),
        comment_text: Some("A stub comment".to_string()),
        commented_time: "1 hour ago".to_string(),
        commentor_url: "/channel/UCx5XG1OV2P6uZZ5FSM9Ttw".to_string(),
        replies_page: Some("stub-replies".to_string()),
        like_count: 3,
        reply_count: 1,
        hearted: false,
        pinned: false,
        verified: true,
        creator_replied: false,
        channel_owner: false,
    }
}

async fn get(path: &str) -> axum::http::Response<Body> {
    let router = app(
        &ServerConfig::default(),
        reqwest::Client::new(),
        StubExtractor,
    );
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
async fn config_returns_the_proxy_base() {
    let response = get("/config").await;
    assert_eq!(response.status(), StatusCode::OK, "/config returns 200");
    assert_eq!(
        response.headers().get(header::CONTENT_TYPE),
        Some(&header::HeaderValue::from_static("application/json")),
        "the response is JSON"
    );
    let body = to_bytes(response.into_body(), 4096)
        .await
        .expect("body reads");
    let value: serde_json::Value = serde_json::from_slice(&body).expect("the body is JSON");
    assert_eq!(
        value.get("imageProxyUrl"),
        Some(&serde_json::Value::String(
            "http://127.0.0.1:8080/proxy".to_string()
        )),
        "imageProxyUrl is the default public URL's proxy base"
    );
}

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

#[tokio::test]
async fn playlist_returns_the_playlist() {
    let (status, value) = get_json("/playlists/PLbZIPy20-1pN7mqjckepWF78ndb6ci_qi").await;
    assert_eq!(status, StatusCode::OK, "/playlists returns 200");
    let keys = value
        .as_object()
        .expect("the response is a JSON object")
        .keys()
        .cloned()
        .collect::<BTreeSet<_>>();
    let expected = [
        "bannerUrl",
        "description",
        "name",
        "nextpage",
        "relatedStreams",
        "thumbnailUrl",
        "uploader",
        "uploaderAvatar",
        "uploaderUrl",
        "videos",
    ]
    .map(String::from)
    .into_iter()
    .collect::<BTreeSet<_>>();
    assert_eq!(
        keys, expected,
        "the key set matches Piped's playlist response"
    );
}

#[tokio::test]
async fn playlist_rejects_a_user_playlist_id() {
    let (status, value) = get_json("/playlists/123e4567-e89b-12d3-a456-426614174000").await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "a UUID playlist ID is rejected with 404"
    );
    assert_eq!(
        value["message"], "user playlists arrive with accounts",
        "the message matches the plan"
    );
}

#[tokio::test]
async fn playlist_nextpage_requires_nextpage() {
    for path in [
        "/nextpage/playlists/PLbZIPy20-1pN7mqjckepWF78ndb6ci_qi",
        "/nextpage/playlists/PLbZIPy20-1pN7mqjckepWF78ndb6ci_qi?nextpage=",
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
async fn playlist_nextpage_returns_the_next_page() {
    let (status, value) =
        get_json("/nextpage/playlists/PLbZIPy20-1pN7mqjckepWF78ndb6ci_qi?nextpage=stub-token")
            .await;
    assert_eq!(status, StatusCode::OK, "/nextpage/playlists returns 200");
    let streams = value["relatedStreams"]
        .as_array()
        .expect("relatedStreams is an array");
    assert_eq!(streams.len(), 1, "the stub returns one stream");
    assert_eq!(
        value["nextpage"],
        serde_json::Value::Null,
        "the stub has no further page"
    );
}

#[tokio::test]
async fn playlist_images_are_proxied() {
    let base = ServerConfig::default().public_url.proxy_base();
    let (_, value) = get_json("/playlists/PLbZIPy20-1pN7mqjckepWF78ndb6ci_qi").await;
    let thumbnail = value["thumbnailUrl"]
        .as_str()
        .expect("the playlist has a thumbnail");
    assert!(
        thumbnail.starts_with(&base),
        "the thumbnail is proxied: {thumbnail}"
    );
    let avatar = value["uploaderAvatar"]
        .as_str()
        .expect("the uploader has an avatar");
    assert!(
        avatar.starts_with(&base),
        "the uploader avatar is proxied: {avatar}"
    );
    let stream_thumbnail = value["relatedStreams"][0]["thumbnail"]
        .as_str()
        .expect("the related stream has a thumbnail");
    assert!(
        stream_thumbnail.starts_with(&base),
        "the related stream thumbnail is proxied: {stream_thumbnail}"
    );
}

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

/// Sends `get` and parses the JSON body into a value, keeping the status.
async fn get_json(path: &str) -> (StatusCode, serde_json::Value) {
    let response = get(path).await;
    let status = response.status();
    let body = to_bytes(response.into_body(), 4096)
        .await
        .expect("body reads");
    let value: serde_json::Value = serde_json::from_slice(&body).expect("the body is JSON");
    (status, value)
}

#[tokio::test]
async fn search_requires_query_and_filter() {
    let (status, value) = get_json("/search").await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "missing q and filter are rejected with 400"
    );
    assert_eq!(
        value["message"], "query and filter are required parameters",
        "the message matches Piped"
    );
}

#[tokio::test]
async fn search_rejects_an_unknown_filter() {
    let (status, value) = get_json("/search?q=a&filter=nope").await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "an unknown filter is rejected with 400"
    );
    assert_eq!(
        value["message"], "invalid filter",
        "the message matches Piped"
    );
}

#[tokio::test]
async fn suggestions_rejects_a_query_longer_than_100_chars() {
    let path = format!("/suggestions?query={}", "a".repeat(101));
    let (status, value) = get_json(&path).await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "a 101-char query is rejected with 400"
    );
    assert_eq!(
        value["message"], "query is too long",
        "the message matches Piped"
    );
}

#[tokio::test]
async fn nextpage_search_requires_nextpage() {
    let (status, value) = get_json("/nextpage/search?q=a").await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "missing nextpage is rejected with 400"
    );
    assert_eq!(
        value["message"], "query and nextpage are required parameter",
        "the message matches Piped"
    );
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
