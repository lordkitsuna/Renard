//! Route tests for the server-rendered channel page (phase 5c-2): the full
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
use model::search::{ContentItem, SearchFilter, SearchResult};
use model::streams::{StreamItem, Streams};
use model::video_id::VideoId;
use relay::RelayConfig;
use server::app::app;
use server::server_config::ServerConfig;
use tower::ServiceExt;

const ID: &str = "UCaaaaaaaaaaaaaaaaaaaaaa";
const ID_NOT_FOUND: &str = "UCbbbbbbbbbbbbbbbbbbbbbb";
const ID_BOOM: &str = "UCcccccccccccccccccccccc";

const CSP: &str = "default-src 'self'; img-src 'self' data: https:; \
                    media-src 'self' blob: https:; frame-ancestors 'none'; \
                    base-uri 'none'; form-action 'self'";

/// The channel double for these tests: `[ID]` succeeds, `[ID_NOT_FOUND]` is
/// missing, `[ID_BOOM]` fails with an upstream error, and the rest are
/// missing.
struct ChannelTestExtractor;

impl Extractor for ChannelTestExtractor {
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
        Err(ExtractError::NotFound)
    }

    async fn search_next(&self, _token: &str) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::NotFound)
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
        match id {
            ID => Ok(Channel {
                id: Some(ID.to_string()),
                name: Some("Test Channel".to_string()),
                avatar_url: Some("https://yt3.ggpht.com/avatar".to_string()),
                banner_url: Some("https://yt3.ggpht.com/banner".to_string()),
                description: Some("A test channel.".to_string()),
                nextpage: Some("tok-2".to_string()),
                subscriber_count: 25000,
                verified: true,
                related_streams: vec![
                    ContentItem::Stream(stream_item("First video", 125)),
                    ContentItem::Stream(stream_item("Second video", 300)),
                ],
                ..Channel::default()
            }),
            ID_BOOM => Err(ExtractError::Throttled),
            _ => Err(ExtractError::NotFound),
        }
    }

    async fn channel_by_name(&self, _name: &str) -> Result<Channel, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn channel_next(&self, _id: &str, nextpage: &str) -> Result<StreamsPage, ExtractError> {
        if nextpage == "tok-2" {
            Ok(StreamsPage {
                nextpage: None,
                related_streams: vec![ContentItem::Stream(stream_item("More video", 100))],
            })
        } else {
            Err(ExtractError::BadNextPage)
        }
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

fn stream_item(title: &str, duration: i64) -> StreamItem {
    StreamItem {
        url: Some(format!("/watch?v={}", title.replace(' ', "-"))),
        title: Some(title.to_string()),
        thumbnail: Some("https://i.ytimg.com/vi/x/hqdefault.jpg".to_string()),
        uploader_name: Some("Test Channel".to_string()),
        uploader_url: Some(format!("/channel/{ID}")),
        uploaded_date: Some("2 years ago".to_string()),
        duration,
        views: 1500,
        ..StreamItem::default()
    }
}

/// The router of the server with the channel double and no account database.
fn router(extractor: ChannelTestExtractor) -> Router {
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
async fn channel_page_works_without_database() {
    let (status, _headers, body) =
        send(router(ChannelTestExtractor), &format!("/ui/channel/{ID}")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("<html"), "layout shell: {body}");
    assert!(
        body.contains("Test Channel"),
        "channel name in the header: {body}"
    );
    assert!(
        body.contains("class=\"channel-banner\""),
        "banner image: {body}"
    );
    assert!(
        body.contains("25.0K subscribers"),
        "subscriber count: {body}"
    );
    assert!(
        body.contains("/ui/watch?v=First-video"),
        "first upload card: {body}"
    );
    assert!(body.contains("Load more"), "load-more control: {body}");
    assert!(
        body.contains("<title>Test Channel</title>"),
        "the channel name is the page title: {body}"
    );
}

#[tokio::test]
async fn channel_more_returns_fragment() {
    let (status, _headers, body) = send(
        router(ChannelTestExtractor),
        &format!("/ui/channel/{ID}/more?page=tok-2"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(!body.contains("<html"), "no layout shell: {body}");
    assert!(
        body.contains("class=\"results\""),
        "the fragment wraps the cards: {body}"
    );
    assert!(
        body.contains("/ui/watch?v=More-video"),
        "the fragment carries the cards: {body}"
    );
    assert!(!body.contains("Load more"), "no further page: {body}");
}

#[tokio::test]
async fn channel_invalid_id_is_400() {
    let (status, _headers, body) =
        send(router(ChannelTestExtractor), "/ui/channel/not-a-channel-id").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        body.contains("<html"),
        "the friendly page sits in the layout: {body}"
    );
    assert!(
        body.contains("Invalid channel ID"),
        "the friendly message: {body}"
    );
    assert!(!body.contains("ExtractError"), "no internals leak: {body}");
}

#[tokio::test]
async fn channel_not_found_is_404() {
    let (status, _headers, body) = send(
        router(ChannelTestExtractor),
        &format!("/ui/channel/{ID_NOT_FOUND}"),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(
        body.contains("<html"),
        "the friendly page sits in the layout: {body}"
    );
    assert!(
        body.contains("Channel not found"),
        "the friendly message: {body}"
    );
    assert!(!body.contains("ExtractError"), "no internals leak: {body}");
}

#[tokio::test]
async fn channel_extractor_error_is_502() {
    let (status, _headers, body) = send(
        router(ChannelTestExtractor),
        &format!("/ui/channel/{ID_BOOM}"),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert!(
        body.contains("<html"),
        "the friendly page sits in the layout: {body}"
    );
    assert!(
        body.contains("Channel is temporarily unavailable"),
        "the friendly message: {body}"
    );
    assert!(!body.contains("ExtractError"), "no internals leak: {body}");
}

#[tokio::test]
async fn channel_more_error_is_swappable_fragment_200() {
    let (status, _headers, body) = send(
        router(ChannelTestExtractor),
        &format!("/ui/channel/{ID}/more?page=broken"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(!body.contains("<html"), "no layout shell: {body}");
    assert!(
        body.contains(
            "<div class=\"error\">Channel is temporarily unavailable. Please try again in a minute.</div>"
        ),
        "the swappable error box: {body}"
    );
}

#[tokio::test]
async fn channel_pages_carry_security_headers() {
    let (_status, headers, _body) =
        send(router(ChannelTestExtractor), &format!("/ui/channel/{ID}")).await;
    assert_security_headers(&headers);

    let (_status, headers, _body) = send(
        router(ChannelTestExtractor),
        &format!("/ui/channel/{ID}/more?page=tok-2"),
    )
    .await;
    assert_security_headers(&headers);
}
