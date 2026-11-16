//! Route tests for the server-rendered playlist page (phase 5c-4): the full
//! page, the htmx load-more fragment, and the validation and error paths.

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Request, StatusCode, header};
use extractor::ExtractError;
use extractor::Extractor;
use model::channel::{Channel, ChannelTabPage, StreamsPage};
use model::comments::CommentsPage;
use model::music_search::MusicSearchKind;
use model::playlist::Playlist;
use model::search::{ContentItem, PlaylistItem, SearchFilter, SearchResult};
use model::streams::{StreamItem, Streams};
use model::video_id::VideoId;
use relay::RelayConfig;
use server::app::app;
use server::server_config::ServerConfig;
use tower::ServiceExt;

const ID: &str = "PL123";
const ID_NOT_FOUND: &str = "PL456";
const ID_BOOM: &str = "PL789";

const CSP: &str = "default-src 'self'; img-src 'self' data: https:; \
                    media-src 'self' blob: https:; frame-ancestors 'none'; \
                    base-uri 'none'; form-action 'self'";

/// The playlist double for these tests: `[ID]` succeeds, `[ID_NOT_FOUND]` is
/// missing, `[ID_BOOM]` fails with an upstream error, and the rest are
/// missing.
struct PlaylistTestExtractor;

impl Extractor for PlaylistTestExtractor {
    async fn streams(&self, _video_id: &VideoId) -> Result<Streams, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn comments(&self, _video_id: &VideoId) -> Result<CommentsPage, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn comments_next(
        &self,
        _video_id: &VideoId,
        _nextpage: &str,
    ) -> Result<CommentsPage, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn search(
        &self,
        _query: &str,
        _filter: SearchFilter,
    ) -> Result<SearchResult, ExtractError> {
        Ok(SearchResult {
            items: vec![playlist_item()],
            nextpage: None,
            ..Default::default()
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

    async fn playlist(&self, id: &str) -> Result<Playlist, ExtractError> {
        match id {
            ID => Ok(Playlist {
                name: Some("Test playlist".to_string()),
                thumbnail_url: Some("https://i.ytimg.com/vi/x/hqdefault.jpg".to_string()),
                description: Some("A test playlist.".to_string()),
                nextpage: Some("tok-2".to_string()),
                uploader: Some("Test Channel".to_string()),
                uploader_url: Some("/channel/UCaaaaaaaaaaaaaaaaaaaaaa".to_string()),
                uploader_avatar: None,
                banner_url: None,
                videos: 2,
                related_streams: vec![
                    ContentItem::Stream(stream_item("First video", 125)),
                    ContentItem::Stream(stream_item("Second video", 300)),
                ],
            }),
            ID_BOOM => Err(ExtractError::Throttled),
            _ => Err(ExtractError::NotFound),
        }
    }

    async fn playlist_next(&self, id: &str, nextpage: &str) -> Result<StreamsPage, ExtractError> {
        if id == ID_NOT_FOUND {
            return Err(ExtractError::NotFound);
        }
        if nextpage == "tok-2" {
            Ok(StreamsPage {
                nextpage: None,
                related_streams: vec![ContentItem::Stream(stream_item("More video", 100))],
            })
        } else {
            Err(ExtractError::BadNextPage)
        }
    }
}

fn stream_item(title: &str, duration: i64) -> StreamItem {
    StreamItem {
        url: Some(format!("/watch?v={}", title.replace(' ', "-"))),
        title: Some(title.to_string()),
        thumbnail: Some("https://i.ytimg.com/vi/x/hqdefault.jpg".to_string()),
        uploader_name: Some("Test Channel".to_string()),
        uploaded_date: Some("2 years ago".to_string()),
        duration,
        views: 1500,
        ..StreamItem::default()
    }
}

fn playlist_item() -> ContentItem {
    ContentItem::Playlist(PlaylistItem {
        url: format!("/playlist?list={ID}"),
        name: Some("Test playlist".to_string()),
        thumbnail: "https://i.ytimg.com/vi/x/hqdefault.jpg".to_string(),
        uploader_name: Some("Test Channel".to_string()),
        videos: 2,
        ..PlaylistItem::default()
    })
}

/// The router of the server with the playlist double and no account database.
fn router(extractor: PlaylistTestExtractor) -> Router {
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
    let bytes = to_bytes(response.into_body(), 64 * 1024)
        .await
        .expect("the body reads");
    (
        status,
        headers,
        String::from_utf8_lossy(&bytes).into_owned(),
    )
}

/// Asserts the web-UI security headers on a response.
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
    assert_eq!(
        headers
            .get(header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok()),
        Some("no-store"),
        "the responses are not cached"
    );
}

#[tokio::test]
async fn playlist_page_works_without_database() {
    let (status, _headers, body) =
        send(router(PlaylistTestExtractor), &format!("/ui/playlist/{ID}")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("<html"), "layout shell: {body}");
    assert!(
        body.contains("Test playlist"),
        "playlist name in the header: {body}"
    );
    assert!(
        body.contains("class=\"playlist-thumbnail\""),
        "thumbnail image: {body}"
    );
    assert!(
        body.contains(&format!("/ui/watch?v=First-video&amp;list={ID}")),
        "first item card with the list parameter: {body}"
    );
    assert!(body.contains("Load more"), "load-more control: {body}");
    assert!(
        !body.contains("playlist-prefs"),
        "no prefs form without a database: {body}"
    );
    assert!(
        body.contains("<title>Test playlist</title>"),
        "the playlist name is the page title: {body}"
    );
}

#[tokio::test]
async fn playlist_more_returns_fragment() {
    let (status, _headers, body) = send(
        router(PlaylistTestExtractor),
        &format!("/ui/playlist/{ID}/more?page=tok-2"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(!body.contains("<html"), "no layout shell: {body}");
    assert!(
        body.contains("class=\"results\""),
        "the fragment wraps the cards: {body}"
    );
    assert!(
        body.contains(&format!("/ui/watch?v=More-video&amp;list={ID}")),
        "the fragment carries the cards: {body}"
    );
    assert!(!body.contains("Load more"), "no further page: {body}");
}

#[tokio::test]
async fn playlist_invalid_id_is_400() {
    // An ID with a disallowed character (a dot): the web-side check is
    // stricter than the JSON route, which only rejects empty IDs.
    let (status, _headers, body) = send(router(PlaylistTestExtractor), "/ui/playlist/a.b").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        body.contains("<html"),
        "the friendly page sits in the layout: {body}"
    );
    assert!(
        body.contains("Invalid playlist ID"),
        "the friendly message: {body}"
    );
    assert!(!body.contains("ExtractError"), "no internals leak: {body}");
}

#[tokio::test]
async fn playlist_not_found_is_404() {
    let (status, _headers, body) = send(
        router(PlaylistTestExtractor),
        &format!("/ui/playlist/{ID_NOT_FOUND}"),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(
        body.contains("<html"),
        "the friendly page sits in the layout: {body}"
    );
    assert!(
        body.contains("Playlist not found"),
        "the friendly message: {body}"
    );
    assert!(!body.contains("ExtractError"), "no internals leak: {body}");
}

#[tokio::test]
async fn playlist_extractor_error_is_friendly_page() {
    let (status, _headers, body) = send(
        router(PlaylistTestExtractor),
        &format!("/ui/playlist/{ID_BOOM}"),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert!(
        body.contains("<html"),
        "the friendly page sits in the layout: {body}"
    );
    assert!(
        body.contains("Playlist is temporarily unavailable"),
        "the friendly message: {body}"
    );
    assert!(!body.contains("ExtractError"), "no internals leak: {body}");
}

#[tokio::test]
async fn ui_playlist_upstream_not_found_is_404() {
    let (status, _headers, body) = send(
        router(PlaylistTestExtractor),
        &format!("/ui/playlist/{ID_NOT_FOUND}"),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(
        body.contains("<html"),
        "the friendly page sits in the layout: {body}"
    );
    assert!(
        body.contains("Playlist not found"),
        "the friendly message: {body}"
    );
    assert!(!body.contains("ExtractError"), "no internals leak: {body}");
}

#[tokio::test]
async fn ui_playlist_more_upstream_not_found_is_404() {
    let (status, _headers, body) = send(
        router(PlaylistTestExtractor),
        &format!("/ui/playlist/{ID_NOT_FOUND}/more?page=tok-2"),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(!body.contains("<html"), "no layout shell: {body}");
    assert!(
        body.contains(r#"<div class="error">Playlist not found.</div>"#),
        "the swappable 404 error box: {body}"
    );
    assert!(!body.contains("ExtractError"), "no internals leak: {body}");
}

#[tokio::test]
async fn playlist_more_error_is_swappable_fragment_200() {
    let (status, _headers, body) = send(
        router(PlaylistTestExtractor),
        &format!("/ui/playlist/{ID}/more?page=broken"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(!body.contains("<html"), "no layout shell: {body}");
    assert!(
        body.contains(
            "<div class=\"error\">Playlist is temporarily unavailable. Please try again in a minute.</div>"
        ),
        "the swappable error box: {body}"
    );
}

#[tokio::test]
async fn playlist_pages_carry_security_headers() {
    let (_status, headers, _body) =
        send(router(PlaylistTestExtractor), &format!("/ui/playlist/{ID}")).await;
    assert_security_headers(&headers);

    let (_status, headers, _body) = send(
        router(PlaylistTestExtractor),
        &format!("/ui/playlist/{ID}/more?page=tok-2"),
    )
    .await;
    assert_security_headers(&headers);
}

#[tokio::test]
async fn search_playlist_link_resolves() {
    let (status, _headers, body) = send(router(PlaylistTestExtractor), "/ui/search?q=test").await;
    assert_eq!(status, StatusCode::OK);
    let href = format!("/ui/playlist/{ID}");
    assert!(
        body.contains(&format!("href=\"{href}\"")),
        "the search renders the playlist link: {body}"
    );
    let (status, _headers, body) = send(router(PlaylistTestExtractor), &href).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "the search playlist link resolves: {body}"
    );
    assert!(
        body.contains("<title>Test playlist</title>"),
        "the resolved page is the playlist: {body}"
    );
}
