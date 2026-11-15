//! Route tests for the player island asset and its watch-page wiring
//! (phase 5d-1): the hashed static script, the cache headers, the security
//! headers, the script tags on the watch page only, and the CSP with
//! `blob:` media for the Shaka Player.

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Request, StatusCode, header};
use extractor::ExtractError;
use extractor::Extractor;
use model::channel::{Channel, ChannelTabPage, StreamsPage};
use model::comments::CommentsPage;
use model::music_search::MusicSearchKind;
use model::playlist::Playlist;
use model::search::{ContentItem, SearchFilter, SearchResult};
use model::streams::{StreamItem, Streams};
use model::video_id::VideoId;
use relay::RelayConfig;
use server::app::app;
use server::server_config::ServerConfig;
use tower::ServiceExt;
use web::{player_hash, player_mini_hash, player_sb_hash, shaka_hash, ui_hash};

const ID: &str = "aaaaaaaaaaa";
const CHANNEL_ID: &str = "UCaaaaaaaaaaaaaaaaaaaaaa";

const CSP: &str = "default-src 'self'; img-src 'self' data: https:; \
                    media-src 'self' blob: https:; frame-ancestors 'none'; \
                    base-uri 'none'; form-action 'self'";

/// The player double for these tests: `[ID]` has streams, the search always
/// succeeds with one item, `[CHANNEL_ID]` is a channel, and everything else
/// is missing.
struct PlayerTestExtractor;

impl Extractor for PlayerTestExtractor {
    async fn streams(&self, video_id: &VideoId) -> Result<Streams, ExtractError> {
        if video_id.as_str() == ID {
            Ok(streams())
        } else {
            Err(ExtractError::NotFound)
        }
    }

    async fn comments(&self, _video_id: &VideoId) -> Result<CommentsPage, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn comments_next(
        &self,
        _video_id: &VideoId,
        _nextpage: &str,
    ) -> Result<CommentsPage, ExtractError> {
        Err(ExtractError::BadNextPage)
    }

    async fn search(
        &self,
        _query: &str,
        _filter: SearchFilter,
    ) -> Result<SearchResult, ExtractError> {
        Ok(SearchResult {
            items: vec![ContentItem::Stream(StreamItem {
                url: Some("/watch?v=dQw4w9WgXcQ".to_string()),
                title: Some("Rust video".to_string()),
                ..StreamItem::default()
            })],
            ..SearchResult::default()
        })
    }

    async fn search_next(&self, _token: &str) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::BadNextPage)
    }

    async fn music_search(
        &self,
        _query: &str,
        _kind: MusicSearchKind,
    ) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn music_search_next(&self, _token: &str) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn suggestions(&self, _query: &str) -> Result<Vec<String>, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn channel(&self, id: &str) -> Result<Channel, ExtractError> {
        if id == CHANNEL_ID {
            Ok(Channel {
                id: Some(CHANNEL_ID.to_string()),
                name: Some("Test Channel".to_string()),
                ..Channel::default()
            })
        } else {
            Err(ExtractError::NotFound)
        }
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
        Err(ExtractError::NotFound)
    }

    async fn playlist_next(&self, _id: &str, _nextpage: &str) -> Result<StreamsPage, ExtractError> {
        Err(ExtractError::NotFound)
    }
}

/// The streams of the test video.
fn streams() -> Streams {
    Streams {
        title: Some("Test Video".to_string()),
        description: Some("A test description.".to_string()),
        thumbnail_url: Some("https://i.ytimg.com/vi/abc/hqdefault.jpg".to_string()),
        uploader: Some("Test Uploader".to_string()),
        uploader_url: Some(format!("/channel/{CHANNEL_ID}")),
        views: 1_000,
        duration: 600,
        ..Streams::default()
    }
}

/// The router of the server with the player double and no account database.
fn router(extractor: PlayerTestExtractor) -> Router {
    app(
        &ServerConfig::default(),
        reqwest::Client::new(),
        extractor,
        RelayConfig::default(),
    )
}

/// Sends the request to the router with a `Host: localhost` header and
/// returns the status, the response headers and the body text.
async fn send(router: Router, path: &str) -> (StatusCode, HeaderMap, String) {
    let request = Request::builder()
        .method("GET")
        .uri(path)
        .header(header::HOST, "localhost")
        .body(Body::empty())
        .expect("the request builds");
    let response = router.oneshot(request).await.expect("the request succeeds");
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = to_bytes(response.into_body(), 1024 * 1024)
        .await
        .expect("the body reads");
    (
        status,
        headers,
        String::from_utf8_lossy(&bytes).into_owned(),
    )
}

/// Asserts the web-UI security headers on a response, excluding the cache
/// policy, which the asset route varies by version hash.
fn assert_security_headers(headers: &HeaderMap) {
    assert_eq!(
        headers
            .get(header::CONTENT_SECURITY_POLICY)
            .and_then(|v| v.to_str().ok()),
        Some(CSP),
        "the CSP is set"
    );
    assert_eq!(
        headers
            .get(header::X_FRAME_OPTIONS)
            .and_then(|v| v.to_str().ok()),
        Some("DENY"),
        "frames are denied"
    );
    assert_eq!(
        headers
            .get(header::X_CONTENT_TYPE_OPTIONS)
            .and_then(|v| v.to_str().ok()),
        Some("nosniff"),
        "sniffing is disabled"
    );
    assert_eq!(
        headers
            .get(header::REFERRER_POLICY)
            .and_then(|v| v.to_str().ok()),
        Some("same-origin"),
        "the referrer policy is same-origin"
    );
}

#[tokio::test]
async fn player_js_served_with_content_type_and_immutable_cache_when_hash_matches() {
    let (status, headers, body) = send(
        router(PlayerTestExtractor),
        &format!("/ui/static/player.js?v={}", player_hash()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the asset is served");
    assert_eq!(
        headers
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok()),
        Some("text/javascript; charset=utf-8"),
        "the content type is JavaScript"
    );
    assert_eq!(
        headers
            .get(header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok()),
        Some("public, max-age=31536000, immutable"),
        "a matching version is immutable"
    );
    assert!(!body.trim().is_empty(), "the body is the embedded script");
}

#[tokio::test]
async fn player_js_no_cache_without_matching_hash() {
    for path in [
        "/ui/static/player.js",
        "/ui/static/player.js?v=0000000000000000",
    ] {
        let (status, headers, _) = send(router(PlayerTestExtractor), path).await;
        assert_eq!(status, StatusCode::OK, "{path} is still served");
        assert_eq!(
            headers
                .get(header::CACHE_CONTROL)
                .and_then(|v| v.to_str().ok()),
            Some("no-cache"),
            "a missing or wrong version is not immutable"
        );
    }
}

#[tokio::test]
async fn player_sb_js_served_with_content_type_and_immutable_cache_when_hash_matches() {
    let (status, headers, body) = send(
        router(PlayerTestExtractor),
        &format!("/ui/static/player-sb.js?v={}", player_sb_hash()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the asset is served");
    assert_eq!(
        headers
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok()),
        Some("text/javascript; charset=utf-8"),
        "the content type is JavaScript"
    );
    assert_eq!(
        headers
            .get(header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok()),
        Some("public, max-age=31536000, immutable"),
        "a matching version is immutable"
    );
    assert!(!body.trim().is_empty(), "the body is the embedded script");
}

#[tokio::test]
async fn player_mini_js_served_with_content_type_and_immutable_cache_when_hash_matches() {
    let (status, headers, body) = send(
        router(PlayerTestExtractor),
        &format!("/ui/static/player-mini.js?v={}", player_mini_hash()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the asset is served");
    assert_eq!(
        headers
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok()),
        Some("text/javascript; charset=utf-8"),
        "the content type is JavaScript"
    );
    assert_eq!(
        headers
            .get(header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok()),
        Some("public, max-age=31536000, immutable"),
        "a matching version is immutable"
    );
    assert!(!body.trim().is_empty(), "the body is the embedded script");
}

#[tokio::test]
async fn watch_page_exposes_player_script_url() {
    let (status, _, body) = send(router(PlayerTestExtractor), &format!("/ui/watch?v={ID}")).await;
    assert_eq!(status, StatusCode::OK, "the watch page renders");
    let expected = format!(
        "data-player-src=\"/ui/static/player.js?v={}\"",
        player_hash()
    );
    assert!(
        body.contains(&expected),
        "the slot carries the versioned player script URL for the ui.js loader"
    );
}

#[tokio::test]
async fn watch_page_exposes_player_sb_script_url() {
    let (status, _, body) = send(router(PlayerTestExtractor), &format!("/ui/watch?v={ID}")).await;
    assert_eq!(status, StatusCode::OK, "the watch page renders");
    let shaka = format!("data-shaka-src=\"/ui/static/shaka.js?v={}\"", shaka_hash());
    let player_sb = format!(
        "data-player-sb-src=\"/ui/static/player-sb.js?v={}\"",
        player_sb_hash()
    );
    assert!(
        body.contains(&shaka),
        "the slot carries the versioned Shaka URL for the ui.js loader"
    );
    assert!(
        body.contains(&player_sb),
        "the slot carries the versioned player-sb URL for the ui.js loader"
    );
}

#[tokio::test]
async fn watch_page_exposes_player_mini_script_url() {
    let (status, _, body) = send(router(PlayerTestExtractor), &format!("/ui/watch?v={ID}")).await;
    assert_eq!(status, StatusCode::OK, "the watch page renders");
    let player_mini = format!(
        "data-player-mini-src=\"/ui/static/player-mini.js?v={}\"",
        player_mini_hash()
    );
    assert!(
        body.contains(&player_mini),
        "the slot carries the versioned player-mini URL for the ui.js loader"
    );
}

/// The slot data attributes the ui.js loader reads must stay watch-only.
fn assert_no_player_src_attributes(body: &str, page: &str) {
    for attribute in [
        "data-shaka-src",
        "data-player-src",
        "data-player-sb-src",
        "data-player-mini-src",
    ] {
        assert!(
            !body.contains(attribute),
            "{page} must not expose the player script URLs"
        );
    }
}

#[tokio::test]
async fn search_page_does_not_load_player_script() {
    let (status, _, body) = send(router(PlayerTestExtractor), "/ui/search?q=test").await;
    assert_eq!(status, StatusCode::OK, "the search page renders");
    assert!(
        !body.contains("player.js"),
        "the player island is only for the watch page"
    );
    assert_no_player_src_attributes(&body, "the search page");
}

#[tokio::test]
async fn search_page_does_not_load_player_sb() {
    let (status, _, body) = send(router(PlayerTestExtractor), "/ui/search?q=test").await;
    assert_eq!(status, StatusCode::OK, "the search page renders");
    assert!(
        !body.contains("player-sb.js"),
        "the player-sb island is only for the watch page"
    );
    assert_no_player_src_attributes(&body, "the search page");
}

#[tokio::test]
async fn channel_page_does_not_load_player_script() {
    let (status, _, body) = send(
        router(PlayerTestExtractor),
        &format!("/ui/channel/{CHANNEL_ID}"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the channel page renders");
    assert!(
        !body.contains("player.js"),
        "the player island is only for the watch page"
    );
    assert_no_player_src_attributes(&body, "the channel page");
}

#[tokio::test]
async fn ui_js_served_with_content_type_and_immutable_cache_when_hash_matches() {
    let (status, headers, body) = send(
        router(PlayerTestExtractor),
        &format!("/ui/static/ui.js?v={}", ui_hash()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the asset is served");
    assert_eq!(
        headers
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok()),
        Some("text/javascript; charset=utf-8"),
        "the content type is JavaScript"
    );
    assert_eq!(
        headers
            .get(header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok()),
        Some("public, max-age=31536000, immutable"),
        "a matching version is immutable"
    );
    assert!(!body.trim().is_empty(), "the body is the embedded script");
}

#[tokio::test]
async fn ui_js_no_cache_without_matching_hash() {
    for path in ["/ui/static/ui.js", "/ui/static/ui.js?v=0000000000000000"] {
        let (status, headers, _) = send(router(PlayerTestExtractor), path).await;
        assert_eq!(status, StatusCode::OK, "{path} is still served");
        assert_eq!(
            headers
                .get(header::CACHE_CONTROL)
                .and_then(|v| v.to_str().ok()),
            Some("no-cache"),
            "a missing or wrong version is not immutable"
        );
    }
}

#[tokio::test]
async fn player_js_carries_security_headers() {
    let (status, headers, _) = send(router(PlayerTestExtractor), "/ui/static/player.js").await;
    assert_eq!(status, StatusCode::OK, "the asset is served");
    assert_security_headers(&headers);
}

#[tokio::test]
async fn csp_allows_blob_media_only() {
    let (_, headers, _) = send(router(PlayerTestExtractor), "/ui/static/player.js").await;
    let csp = headers
        .get(header::CONTENT_SECURITY_POLICY)
        .and_then(|v| v.to_str().ok())
        .expect("the CSP is set");
    assert_eq!(csp, CSP, "the CSP is the expected value");
    assert!(
        csp.contains("media-src 'self' blob: https:"),
        "media may load from self, blob or https"
    );
    assert_eq!(
        csp.matches("blob:").count(),
        1,
        "blob: appears only in the media-src directive"
    );
}

#[tokio::test]
async fn shaka_js_served_with_content_type_and_immutable_cache_when_hash_matches() {
    let (status, headers, body) = send(
        router(PlayerTestExtractor),
        &format!("/ui/static/shaka.js?v={}", shaka_hash()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the asset is served");
    assert_eq!(
        headers
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok()),
        Some("text/javascript; charset=utf-8"),
        "the content type is JavaScript"
    );
    assert_eq!(
        headers
            .get(header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok()),
        Some("public, max-age=31536000, immutable"),
        "a matching version is immutable"
    );
    assert!(!body.trim().is_empty(), "the body is the embedded script");
}

#[tokio::test]
async fn search_page_does_not_load_shaka() {
    let (status, _, body) = send(router(PlayerTestExtractor), "/ui/search?q=test").await;
    assert_eq!(status, StatusCode::OK, "the search page renders");
    assert!(
        !body.contains("shaka.js"),
        "Shaka is only for the watch page"
    );
    assert_no_player_src_attributes(&body, "the search page");
}

#[tokio::test]
async fn channel_page_does_not_load_shaka() {
    let (status, _, body) = send(
        router(PlayerTestExtractor),
        &format!("/ui/channel/{CHANNEL_ID}"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the channel page renders");
    assert!(
        !body.contains("shaka.js"),
        "Shaka is only for the watch page"
    );
    assert_no_player_src_attributes(&body, "the channel page");
}

#[tokio::test]
async fn watch_page_csp_has_blob_media_src() {
    let (status, headers, _) =
        send(router(PlayerTestExtractor), &format!("/ui/watch?v={ID}")).await;
    assert_eq!(status, StatusCode::OK, "the watch page renders");
    let csp = headers
        .get(header::CONTENT_SECURITY_POLICY)
        .and_then(|v| v.to_str().ok())
        .expect("the CSP is set");
    assert!(
        csp.contains("media-src 'self' blob: https:"),
        "the watch page CSP allows blob media"
    );
}
