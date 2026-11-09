//! Playlist route tests.

mod common;

use std::collections::BTreeSet;

use axum::http::StatusCode;
use common::accounts::NOT_ENABLED;
use common::get_json;
use server::server_config::ServerConfig;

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
        value["error"], NOT_ENABLED,
        "a UUID playlist ID answers the standard no-db error"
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
