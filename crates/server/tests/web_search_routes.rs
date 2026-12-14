//! Route tests for the server-rendered search pages (phase 5c-1): the
//! search page, the htmx load-more fragment, and the vendored htmx asset.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Request, StatusCode, header};
use extractor::ExtractError;
use extractor::Extractor;
use model::channel::{Channel, ChannelTabPage, StreamsPage};
use model::comments::CommentsPage;
use model::music_search::MusicSearchKind;
use model::playlist::Playlist;
use model::search::{ChannelItem, ContentItem, PlaylistItem, SearchFilter, SearchResult};
use model::streams::{StreamItem, Streams};
use model::video_id::VideoId;
use relay::RelayConfig;
use server::app::app;
use server::server_config::ServerConfig;
use tower::ServiceExt;
use web::htmx_hash;

const CSP: &str = "default-src 'self'; img-src 'self' data:; \
                   media-src 'self' blob: https:; frame-ancestors 'none'; \
                   base-uri 'none'; form-action 'self'";

/// The search double for these tests: every query except `"boom"` succeeds
/// with items matching the filter, `"boom"` fails to exercise the 502 path,
/// and the length of the last query is recorded for the truncation test.
struct SearchTestExtractor {
    last_query_len: Arc<AtomicUsize>,
}

impl Extractor for SearchTestExtractor {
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
        query: &str,
        filter: SearchFilter,
    ) -> Result<SearchResult, ExtractError> {
        self.last_query_len.store(query.len(), Ordering::SeqCst);
        if query == "boom" {
            return Err(ExtractError::NotFound);
        }
        Ok(search_result_for(filter))
    }

    async fn search_next(&self, token: &str) -> Result<SearchResult, ExtractError> {
        if token == "tok-2" {
            Ok(SearchResult {
                items: vec![stream_item()],
                nextpage: Some("tok-3".to_string()),
                ..Default::default()
            })
        } else {
            Err(ExtractError::BadNextPage)
        }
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

    async fn playlist(&self, _id: &str) -> Result<Playlist, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn playlist_next(&self, _id: &str, _nextpage: &str) -> Result<StreamsPage, ExtractError> {
        Err(ExtractError::NotFound)
    }
}

/// The items of one search page, matching the filter.
fn search_result_for(filter: SearchFilter) -> SearchResult {
    let items = match filter {
        SearchFilter::All => vec![stream_item(), channel_item(), playlist_item()],
        SearchFilter::Videos => vec![stream_item()],
        SearchFilter::Channels => vec![channel_item()],
        SearchFilter::Playlists => vec![playlist_item()],
        _ => vec![stream_item()],
    };
    SearchResult {
        items,
        nextpage: Some("tok-2".to_string()),
        ..Default::default()
    }
}

fn stream_item() -> ContentItem {
    ContentItem::Stream(StreamItem {
        url: Some("/watch?v=dQw4w9WgXcQ".to_string()),
        title: Some("Rust video".to_string()),
        thumbnail: Some("https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg".to_string()),
        uploader_name: Some("Some Channel".to_string()),
        uploader_url: Some("/channel/UCabc".to_string()),
        uploaded_date: Some("2 years ago".to_string()),
        duration: 125,
        views: 1500,
        ..StreamItem::default()
    })
}

fn channel_item() -> ContentItem {
    ContentItem::Channel(ChannelItem {
        url: "/channel/UCabc".to_string(),
        name: Some("Some Channel".to_string()),
        thumbnail: "https://yt3.ggpht.com/abc".to_string(),
        subscribers: 25000,
        verified: true,
        ..ChannelItem::default()
    })
}

fn playlist_item() -> ContentItem {
    ContentItem::Playlist(PlaylistItem {
        url: "/playlist?list=PL123".to_string(),
        name: Some("My playlist".to_string()),
        thumbnail: "https://i.ytimg.com/vi/abc/hqdefault.jpg".to_string(),
        uploader_name: Some("Some Channel".to_string()),
        videos: 12,
        ..PlaylistItem::default()
    })
}

/// The router of the server with the search double and no account database.
fn router(extractor: SearchTestExtractor) -> Router {
    app(&ServerConfig::default(), extractor, RelayConfig::default())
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
async fn search_empty_query_renders_form_only() {
    let extractor = SearchTestExtractor {
        last_query_len: Arc::new(AtomicUsize::new(0)),
    };
    let (status, _headers, body) = send(router(extractor), "/ui/search?q=").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("<html"), "layout shell: {body}");
    assert!(
        body.contains("Enter a query above to search."),
        "empty-query hint: {body}"
    );
    assert!(!body.contains("<article"), "no cards: {body}");
    assert!(!body.contains("Load more"), "no load-more control: {body}");
}

#[tokio::test]
async fn search_page_works_without_database() {
    let extractor = SearchTestExtractor {
        last_query_len: Arc::new(AtomicUsize::new(0)),
    };
    let (status, _headers, body) = send(router(extractor), "/ui/search?q=rust").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("<html"), "layout shell: {body}");
    assert!(
        body.contains("/ui/watch?v=dQw4w9WgXcQ"),
        "video card links to the watch page: {body}"
    );
    assert!(body.contains("Rust video"), "video card title: {body}");
}

#[tokio::test]
async fn search_page_renders_results_for_videos_channels_playlists() {
    let extractor = SearchTestExtractor {
        last_query_len: Arc::new(AtomicUsize::new(0)),
    };
    let (status, _headers, body) = send(router(extractor), "/ui/search?q=rust").await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        body.contains("/ui/watch?v=dQw4w9WgXcQ"),
        "the default filter renders video results: {body}"
    );

    let (status, _headers, body) = send(
        router(SearchTestExtractor {
            last_query_len: Arc::new(AtomicUsize::new(0)),
        }),
        "/ui/search?q=rust&filter=channels",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        body.contains("class=\"card card-channel\""),
        "the channel filter renders a channel card: {body}"
    );
    assert!(
        body.contains("/ui/channel/UCabc"),
        "the channel card links to the channel page: {body}"
    );

    let (status, _headers, body) = send(
        router(SearchTestExtractor {
            last_query_len: Arc::new(AtomicUsize::new(0)),
        }),
        "/ui/search?q=rust&filter=playlists",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        body.contains("class=\"card card-playlist\""),
        "the playlist filter renders a playlist card: {body}"
    );
    assert!(
        body.contains("/ui/playlist/PL123"),
        "the playlist card links to the playlist page: {body}"
    );

    let (status, _headers, body) = send(
        router(SearchTestExtractor {
            last_query_len: Arc::new(AtomicUsize::new(0)),
        }),
        "/ui/search?q=rust&filter=bogus",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        body.contains("/ui/watch?v=dQw4w9WgXcQ"),
        "an unknown filter falls back to videos: {body}"
    );
}

#[tokio::test]
async fn search_more_returns_fragment_with_next_control() {
    let extractor = SearchTestExtractor {
        last_query_len: Arc::new(AtomicUsize::new(0)),
    };
    let (status, _headers, body) = send(
        router(extractor),
        "/ui/search/more?q=rust&filter=videos&page=tok-2",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(!body.contains("<html"), "no layout shell: {body}");
    assert!(
        body.contains("class=\"results\""),
        "the fragment wraps the cards: {body}"
    );
    assert!(
        body.contains("/ui/watch?v=dQw4w9WgXcQ"),
        "the fragment carries the cards: {body}"
    );
    assert!(
        body.contains("hx-get=\"/ui/search/more?q=rust&amp;filter=videos&amp;page=tok-3\""),
        "the next control points at the next token: {body}"
    );
    assert!(body.contains("Load more"), "load-more label: {body}");
}

#[tokio::test]
async fn search_extractor_error_is_friendly_502() {
    let extractor = SearchTestExtractor {
        last_query_len: Arc::new(AtomicUsize::new(0)),
    };
    let (status, _headers, body) = send(router(extractor), "/ui/search?q=boom").await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert!(
        body.contains("<html"),
        "the friendly page sits in the layout: {body}"
    );
    assert!(
        body.contains("Search is temporarily unavailable"),
        "the friendly message: {body}"
    );
    assert!(!body.contains("ExtractError"), "no internals leak: {body}");
}

#[tokio::test]
async fn search_more_error_is_swappable_fragment_200() {
    let extractor = SearchTestExtractor {
        last_query_len: Arc::new(AtomicUsize::new(0)),
    };
    let (status, _headers, body) = send(
        router(extractor),
        "/ui/search/more?q=rust&filter=videos&page=broken",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(!body.contains("<html"), "no layout shell: {body}");
    assert!(
        body.contains(
            "<div class=\"error\">Search is temporarily unavailable. Please try again in a minute.</div>"
        ),
        "the swappable error box: {body}"
    );
}

#[tokio::test]
async fn htmx_asset_served_with_hash_and_content_type() {
    let extractor = SearchTestExtractor {
        last_query_len: Arc::new(AtomicUsize::new(0)),
    };
    let url = format!("/ui/static/htmx.min.js?v={}", htmx_hash());
    let (status, headers, body) = send(router(extractor), &url).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        headers
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok()),
        Some("text/javascript; charset=utf-8"),
        "htmx is served as javascript"
    );
    let cache = headers
        .get(header::CACHE_CONTROL)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");
    assert!(
        cache.contains("immutable"),
        "the versioned asset is immutable: {cache}"
    );
    assert!(
        !body.is_empty() && body.contains("htmx"),
        "the vendored htmx script: {} bytes",
        body.len()
    );
}

#[tokio::test]
async fn search_pages_carry_security_headers() {
    let extractor = SearchTestExtractor {
        last_query_len: Arc::new(AtomicUsize::new(0)),
    };
    let (status, headers, _body) = send(router(extractor), "/ui/search?q=rust").await;
    assert_eq!(status, StatusCode::OK);
    assert_security_headers(&headers);

    let extractor = SearchTestExtractor {
        last_query_len: Arc::new(AtomicUsize::new(0)),
    };
    let (_status, headers, _body) = send(
        router(extractor),
        "/ui/search/more?q=rust&filter=videos&page=tok-2",
    )
    .await;
    assert_security_headers(&headers);
}

#[tokio::test]
async fn search_long_query_is_truncated() {
    let last_query_len = Arc::new(AtomicUsize::new(0));
    let extractor = SearchTestExtractor {
        last_query_len: last_query_len.clone(),
    };
    let url = format!("/ui/search?q={}", "a".repeat(300));
    let (status, _headers, _body) = send(router(extractor), &url).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        last_query_len.load(Ordering::SeqCst),
        200,
        "the extractor receives the truncated query"
    );
}

/// Owner 12-14: web pages load every thumbnail and avatar through the
/// instance's image proxy, so the browser never contacts YouTube itself.
#[tokio::test]
async fn search_cards_load_images_through_the_proxy() {
    let config = ServerConfig::default();
    let base = config.public_url.proxy_base();
    let expected = |url: &str| {
        api::proxy_images::proxy_any_image(Some(url.to_owned()), &base, None)
            .expect("an image url proxies")
    };
    for (filter, upstream) in [
        ("videos", "https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg"),
        ("channels", "https://yt3.ggpht.com/abc"),
        ("playlists", "https://i.ytimg.com/vi/abc/hqdefault.jpg"),
    ] {
        let extractor = SearchTestExtractor {
            last_query_len: Arc::new(AtomicUsize::new(0)),
        };
        let path = format!("/ui/search?q=rust&filter={filter}");
        let (status, _headers, body) = send(router(extractor), &path).await;
        assert_eq!(status, StatusCode::OK);
        let proxied = expected(upstream);
        assert_ne!(proxied, upstream, "the image is rewritten");
        assert!(
            body.contains(&format!("src=\"{}\"", proxied.replace('&', "&amp;")))
                || body.contains(&format!("src=\"{proxied}\"")),
            "{filter}: the card's image goes through the proxy ({proxied}): {body}"
        );
        assert!(
            !body.contains("src=\"https://i.ytimg.com") && !body.contains("src=\"https://yt3."),
            "{filter}: no image loads from YouTube directly: {body}"
        );
    }
}
