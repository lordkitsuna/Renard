//! The YouTube-style site URL routes (`/watch`, `/shorts`, `/live`, `/embed`,
//! `/v`, `/clip`, `/playlist`, `/results`, `/@handle`) redirect to the web UI pages.

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use extractor::ExtractError;
use extractor::Extractor;
use model::channel::{Channel, ChannelTabPage, StreamsPage};
use model::comments::CommentsPage;
use model::music_search::MusicSearchKind;
use model::playlist::Playlist;
use model::search::{SearchFilter, SearchResult};
use model::streams::Streams;
use model::video_id::VideoId;
use relay::RelayConfig;
use server::app::app;
use server::server_config::ServerConfig;
use tower::ServiceExt;

/// A local stub: like the shared `StubExtractor`, except `channel_by_name`
/// knows the name "channel" (shared stub always returns NotFound).
struct HandleStubExtractor;

const STUB_CHANNEL_ID: &str = "UCuAXFkgsw1L7xaCfnd5JJOw";

fn stub_channel() -> Channel {
    Channel {
        id: Some(STUB_CHANNEL_ID.to_string()),
        name: Some("Channel Name".to_string()),
        avatar_url: None,
        banner_url: None,
        description: None,
        nextpage: None,
        subscriber_count: -1,
        verified: false,
        related_streams: Vec::new(),
        tabs: Vec::new(),
    }
}

impl Extractor for HandleStubExtractor {
    async fn streams(&self, video_id: &VideoId) -> Result<Streams, ExtractError> {
        common::StubExtractor.streams(video_id).await
    }

    async fn resolve_clip(&self, clip_id: &str) -> Result<VideoId, ExtractError> {
        common::StubExtractor.resolve_clip(clip_id).await
    }

    async fn comments(&self, video_id: &VideoId) -> Result<CommentsPage, ExtractError> {
        common::StubExtractor.comments(video_id).await
    }

    async fn comments_next(
        &self,
        video_id: &VideoId,
        nextpage: &str,
    ) -> Result<CommentsPage, ExtractError> {
        common::StubExtractor
            .comments_next(video_id, nextpage)
            .await
    }

    async fn search(
        &self,
        query: &str,
        filter: SearchFilter,
    ) -> Result<SearchResult, ExtractError> {
        common::StubExtractor.search(query, filter).await
    }

    async fn search_next(&self, token: &str) -> Result<SearchResult, ExtractError> {
        common::StubExtractor.search_next(token).await
    }

    async fn music_search(
        &self,
        query: &str,
        kind: MusicSearchKind,
    ) -> Result<SearchResult, ExtractError> {
        common::StubExtractor.music_search(query, kind).await
    }

    async fn music_search_next(&self, token: &str) -> Result<SearchResult, ExtractError> {
        common::StubExtractor.music_search_next(token).await
    }

    async fn suggestions(&self, query: &str) -> Result<Vec<String>, ExtractError> {
        common::StubExtractor.suggestions(query).await
    }

    async fn channel(&self, id: &str) -> Result<Channel, ExtractError> {
        common::StubExtractor.channel(id).await
    }

    async fn channel_by_name(&self, name: &str) -> Result<Channel, ExtractError> {
        // The handle keeps its `@` (the extractor reads it as a handle).
        if name == "@channel" {
            Ok(stub_channel())
        } else {
            Err(ExtractError::NotFound)
        }
    }

    async fn channel_next(&self, id: &str, nextpage: &str) -> Result<StreamsPage, ExtractError> {
        common::StubExtractor.channel_next(id, nextpage).await
    }

    async fn channel_tab(
        &self,
        data: &str,
        nextpage: Option<&str>,
    ) -> Result<ChannelTabPage, ExtractError> {
        common::StubExtractor.channel_tab(data, nextpage).await
    }

    async fn playlist(&self, id: &str) -> Result<Playlist, ExtractError> {
        common::StubExtractor.playlist(id).await
    }

    async fn playlist_next(&self, id: &str, nextpage: &str) -> Result<StreamsPage, ExtractError> {
        common::StubExtractor.playlist_next(id, nextpage).await
    }
}

/// Sends `path` to the stub router and returns the response, adding an
/// `Accept` header when given.
async fn get(path: &str, accept: Option<&str>) -> axum::http::Response<Body> {
    let router = app(
        &ServerConfig::default(),
        HandleStubExtractor,
        RelayConfig::default(),
    );
    let mut builder = Request::builder().uri(path);
    if let Some(accept) = accept {
        builder = builder.header(header::ACCEPT, accept);
    }
    router
        .oneshot(builder.body(Body::empty()).expect("request builds"))
        .await
        .expect("request succeeds")
}

/// The response's `Location` header as a string.
fn location(response: axum::http::Response<Body>) -> Option<String> {
    response
        .headers()
        .get(header::LOCATION)
        .and_then(|value| value.to_str().ok())
        .map(|value| value.to_string())
}

#[tokio::test]
async fn root_redirects_to_ui() {
    let response = get("/", None).await;
    assert_eq!(
        response.status(),
        StatusCode::SEE_OTHER,
        "the root is a 303"
    );
    assert_eq!(
        location(response),
        Some("/ui/".to_string()),
        "the root goes to /ui/"
    );
}

#[tokio::test]
async fn watch_redirects_to_ui() {
    let response = get("/watch?v=dQw4w9WgXcQ", None).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER, "/watch is a 303");
    assert_eq!(
        location(response),
        Some("/ui/watch?v=dQw4w9WgXcQ".to_string()),
        "/watch carries the video id"
    );
}

#[tokio::test]
async fn watch_time_spec_converted_to_seconds() {
    let response = get("/watch?v=dQw4w9WgXcQ&t=1m30s", None).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER, "/watch is a 303");
    assert_eq!(
        location(response),
        Some("/ui/watch?v=dQw4w9WgXcQ&t=90".to_string()),
        "1m30s is 90 seconds"
    );
}

#[tokio::test]
async fn watch_unparsable_time_is_dropped() {
    let response = get("/watch?v=dQw4w9WgXcQ&t=junk", None).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER, "/watch is a 303");
    assert_eq!(
        location(response),
        Some("/ui/watch?v=dQw4w9WgXcQ".to_string()),
        "an unparsable t is dropped"
    );
}

#[tokio::test]
async fn watch_list_kept_when_valid() {
    let response = get("/watch?v=dQw4w9WgXcQ&list=PLabcd1234", None).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER, "/watch is a 303");
    assert_eq!(
        location(response),
        Some("/ui/watch?v=dQw4w9WgXcQ&list=PLabcd1234".to_string()),
        "a valid list id is kept"
    );
}

#[tokio::test]
async fn watch_list_dropped_when_invalid() {
    let response = get("/watch?v=dQw4w9WgXcQ&list=x", None).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER, "/watch is a 303");
    assert_eq!(
        location(response),
        Some("/ui/watch?v=dQw4w9WgXcQ".to_string()),
        "an invalid list id is dropped"
    );
}

#[tokio::test]
async fn shorts_live_embed_and_v_redirect_to_watch() {
    for path in [
        "/shorts/dQw4w9WgXcQ",
        "/live/dQw4w9WgXcQ",
        "/embed/dQw4w9WgXcQ",
        "/v/dQw4w9WgXcQ",
    ] {
        let response = get(path, None).await;
        assert_eq!(response.status(), StatusCode::SEE_OTHER, "{path} is a 303");
        assert_eq!(
            location(response),
            Some("/ui/watch?v=dQw4w9WgXcQ".to_string()),
            "{path} goes to the watch page"
        );
    }
}

#[tokio::test]
async fn clip_links_redirect_to_the_clipped_video() {
    let response = get(&format!("/clip/{}", common::STUB_CLIP), None).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(
        location(response),
        Some(format!("/ui/watch?v={}", common::STUB_CLIPPED_VIDEO))
    );
    let response = get("/clip/UgkxUnknownClip", None).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND, "an unknown clip");
    let response = get("/clip/bad%20id", None).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND, "a malformed id");
}

#[tokio::test]
async fn playlist_redirects_to_ui_playlist() {
    let response = get("/playlist?list=PLabcd1234", None).await;
    assert_eq!(
        response.status(),
        StatusCode::SEE_OTHER,
        "/playlist is a 303"
    );
    assert_eq!(
        location(response),
        Some("/ui/playlist/PLabcd1234".to_string()),
        "/playlist carries the playlist id"
    );
}

#[tokio::test]
async fn results_redirects_to_ui_search_encoded() {
    let response = get("/results?search_query=hello+world", None).await;
    assert_eq!(
        response.status(),
        StatusCode::SEE_OTHER,
        "/results is a 303"
    );
    assert_eq!(
        location(response),
        Some("/ui/search?q=hello%20world".to_string()),
        "the query is truncated and percent-encoded"
    );
}

#[tokio::test]
async fn channel_html_accept_redirects_to_ui() {
    let response = get("/channel/UCuAXFkgsw1L7xaCfnd5JJOw", Some("text/html")).await;
    assert_eq!(
        response.status(),
        StatusCode::SEE_OTHER,
        "an HTML accept on /channel is a 303"
    );
    assert_eq!(
        location(response),
        Some("/ui/channel/UCuAXFkgsw1L7xaCfnd5JJOw".to_string()),
        "/channel goes to the channel page"
    );
}

#[tokio::test]
async fn channel_answers_vary_on_accept() {
    let response = get("/channel/UCuAXFkgsw1L7xaCfnd5JJOw", Some("text/html")).await;
    let vary: Vec<String> = response
        .headers()
        .get_all(axum::http::header::VARY)
        .iter()
        .filter_map(|value| value.to_str().ok().map(str::to_owned))
        .collect();
    assert!(
        vary.iter().any(|value| value == "Accept"),
        "a cache must key /channel on Accept (JSON or a redirect): {vary:?}"
    );
}

#[tokio::test]
async fn channel_html_accept_refuses_an_invalid_id() {
    let response = get("/channel/..%2F..%2Fx%2Ffeed", Some("text/html")).await;
    assert_eq!(
        response.status(),
        StatusCode::BAD_REQUEST,
        "an id that is no channel id is refused, not redirected"
    );
    assert_eq!(location(response), None, "no Location is sent");
}

#[tokio::test]
async fn yt_handle_redirects_to_channel_id() {
    let response = get("/@channel", None).await;
    assert_eq!(
        response.status(),
        StatusCode::SEE_OTHER,
        "/@handle is a 303"
    );
    assert_eq!(
        location(response),
        Some("/ui/channel/UCuAXFkgsw1L7xaCfnd5JJOw".to_string()),
        "the handle resolves to the channel id"
    );
}

#[tokio::test]
async fn yt_handle_tab_redirects_to_channel_id() {
    let response = get("/@channel/videos", None).await;
    assert_eq!(
        response.status(),
        StatusCode::SEE_OTHER,
        "/@handle/tab is a 303"
    );
    assert_eq!(
        location(response),
        Some("/ui/channel/UCuAXFkgsw1L7xaCfnd5JJOw".to_string()),
        "the tab is accepted and ignored"
    );
}
