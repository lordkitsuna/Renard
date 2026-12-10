//! Route tests for the server-rendered watch page (phase 5c-3): the full
//! page, the htmx comments and replies fragments, and the validation and
//! error paths.

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Request, StatusCode, header};
use extractor::ExtractError;
use extractor::Extractor;
use model::channel::{Channel, ChannelTabPage, StreamsPage};
use model::comments::{Comment, CommentsPage};
use model::music_search::MusicSearchKind;
use model::playlist::Playlist;
use model::search::{SearchFilter, SearchResult};
use model::streams::Streams;
use model::video_id::VideoId;
use relay::RelayConfig;
use server::app::app;
use server::server_config::ServerConfig;
use tower::ServiceExt;

const ID: &str = "aaaaaaaaaaa";
const ID_NOT_FOUND: &str = "bbbbbbbbbbb";
const ID_BOOM: &str = "ccccccccccc";
const ID_COMMENT_FAIL: &str = "ddddddddddd";
const ID_LONG: &str = "eeeeeeeeeee";
const ID_AGE: &str = "fffffffffff";
const ID_PRIVATE: &str = "ggggggggggg";
const ID_BOT: &str = "hhhhhhhhhhh";

const CSP: &str = "default-src 'self'; img-src 'self' data: https:; \
                    media-src 'self' blob: https:; frame-ancestors 'none'; \
                    base-uri 'none'; form-action 'self'";

/// The watch double for these tests: `[ID]` succeeds for both streams and
/// comments, `[ID_COMMENT_FAIL]` has streams but failing comments,
/// `[ID_LONG]` has a long description, `[ID_NOT_FOUND]` is missing,
/// `[ID_BOOM]` fails with an upstream error, `[ID_AGE]`, `[ID_PRIVATE]`
/// and `[ID_BOT]` are refused with YouTube's age, private and bot-check
/// texts, and the rest are missing.
struct WatchTestExtractor;

fn unavailable(reason: &str) -> ExtractError {
    ExtractError::Unavailable {
        reason: reason.to_owned(),
    }
}

impl Extractor for WatchTestExtractor {
    async fn streams(&self, video_id: &VideoId) -> Result<Streams, ExtractError> {
        match video_id.as_str() {
            ID | ID_COMMENT_FAIL => Ok(streams()),
            ID_LONG => Ok(Streams {
                description: Some("x".repeat(2000)),
                ..streams()
            }),
            ID_BOOM => Err(ExtractError::Throttled),
            ID_AGE => Err(unavailable("Sign in to confirm your age")),
            ID_PRIVATE => Err(unavailable("This video is private")),
            ID_BOT => Err(unavailable("Sign in to confirm you're not a bot")),
            _ => Err(ExtractError::NotFound),
        }
    }

    async fn comments(&self, video_id: &VideoId) -> Result<CommentsPage, ExtractError> {
        if video_id.as_str() == ID {
            Ok(CommentsPage {
                comments: vec![comment()],
                ..CommentsPage::default()
            })
        } else {
            Err(ExtractError::Throttled)
        }
    }

    async fn comments_next(
        &self,
        video_id: &VideoId,
        nextpage: &str,
    ) -> Result<CommentsPage, ExtractError> {
        if video_id.as_str() != ID {
            return Err(ExtractError::BadNextPage);
        }
        match nextpage {
            "tok-2" => Ok(CommentsPage {
                comments: vec![comment()],
                nextpage: Some("tok-3".to_string()),
                ..CommentsPage::default()
            }),
            "replies-1" => Ok(CommentsPage {
                comments: vec![comment()],
                ..CommentsPage::default()
            }),
            _ => Err(ExtractError::BadNextPage),
        }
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

/// The streams of the test video.
fn streams() -> Streams {
    Streams {
        title: Some("Test Video".to_string()),
        description: Some("A test description.".to_string()),
        thumbnail_url: Some("https://i.ytimg.com/vi/abc/hqdefault.jpg".to_string()),
        uploader: Some("Test Uploader".to_string()),
        uploader_url: Some("/channel/UCaaaaaaaaaaaaaaaaaaaaaa".to_string()),
        views: 1_000,
        duration: 600,
        ..Streams::default()
    }
}

/// One comment used by the fragment tests.
fn comment() -> Comment {
    Comment {
        author: "Someone".to_string(),
        comment_id: "cid1".to_string(),
        comment_text: Some("A comment".to_string()),
        commented_time: "1 day ago".to_string(),
        ..Comment::default()
    }
}

/// The router of the server with the watch double and no account database.
fn router(extractor: WatchTestExtractor) -> Router {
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
async fn watch_page_works_without_database() {
    let (status, _headers, body) =
        send(router(WatchTestExtractor), &format!("/ui/watch?v={ID}")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("<html"), "layout shell: {body}");
    assert!(
        body.contains("<title>Test Video</title>"),
        "the video title is the page title: {body}"
    );
    assert!(
        body.contains("<div id=\"player-slot\""),
        "the player mount slot: {body}"
    );
    assert!(
        body.contains(&format!("data-video-id=\"{ID}\"")),
        "the video id on the slot: {body}"
    );
    assert!(
        !body.contains("data-no-history"),
        "no history opt-out without a database: {body}"
    );
    assert!(body.contains("Test Uploader"), "the uploader row: {body}");
    assert!(
        body.contains("class=\"comment\""),
        "the comment items: {body}"
    );
}

#[tokio::test]
async fn watch_missing_or_invalid_id_is_400() {
    let (status, _headers, body) = send(router(WatchTestExtractor), "/ui/watch").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        body.contains("<html"),
        "the friendly page sits in the layout: {body}"
    );
    assert!(
        body.contains("Invalid video ID"),
        "the friendly message: {body}"
    );
    assert!(!body.contains("ExtractError"), "no internals leak: {body}");

    let (status, _headers, _body) = send(router(WatchTestExtractor), "/ui/watch?v=not!valid").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn watch_not_found_is_404() {
    let (status, _headers, body) = send(
        router(WatchTestExtractor),
        &format!("/ui/watch?v={ID_NOT_FOUND}"),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(
        body.contains("<html"),
        "the friendly page sits in the layout: {body}"
    );
    assert!(
        body.contains("Video not found"),
        "the friendly message: {body}"
    );
    assert!(!body.contains("ExtractError"), "no internals leak: {body}");
}

#[tokio::test]
async fn watch_extractor_error_is_502() {
    let (status, _headers, body) = send(
        router(WatchTestExtractor),
        &format!("/ui/watch?v={ID_BOOM}"),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert!(
        body.contains("<html"),
        "the friendly page sits in the layout: {body}"
    );
    assert!(
        body.contains("Video is temporarily unavailable"),
        "the friendly message: {body}"
    );
    assert!(!body.contains("ExtractError"), "no internals leak: {body}");
}

/// An age-restricted video says plainly that it cannot play here and links
/// to YouTube, instead of "temporarily unavailable" or "Sign in".
#[tokio::test]
async fn watch_age_restricted_is_403_with_a_clear_message() {
    let (status, _headers, body) =
        send(router(WatchTestExtractor), &format!("/ui/watch?v={ID_AGE}")).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(body.contains("Age-restricted video"), "{body}");
    assert!(body.contains(api::AGE_RESTRICTED_MESSAGE), "{body}");
    assert!(
        body.contains(&format!(
            "href=\"https://www.youtube.com/watch?v={ID_AGE}\""
        )),
        "links to the video on YouTube: {body}"
    );
    assert!(!body.contains("temporarily"), "not a retry message: {body}");
}

/// A lasting refusal shows YouTube's reason; a bot check stays temporary.
#[tokio::test]
async fn watch_lasting_refusals_show_the_reason() {
    let (status, _headers, body) = send(
        router(WatchTestExtractor),
        &format!("/ui/watch?v={ID_PRIVATE}"),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(body.contains("Video unavailable"), "{body}");
    assert!(body.contains("This video is private"), "{body}");

    let (status, _headers, body) =
        send(router(WatchTestExtractor), &format!("/ui/watch?v={ID_BOT}")).await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert!(body.contains("Video is temporarily unavailable"), "{body}");
}

#[tokio::test]
async fn watch_page_survives_comment_failure() {
    let (status, _headers, body) = send(
        router(WatchTestExtractor),
        &format!("/ui/watch?v={ID_COMMENT_FAIL}"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        body.contains("<title>Test Video</title>"),
        "the video still renders: {body}"
    );
    assert!(
        body.contains("Comments are unavailable."),
        "the comments placeholder: {body}"
    );
}

#[tokio::test]
async fn watch_comments_fragment_returns_next_control() {
    let (status, _headers, body) = send(
        router(WatchTestExtractor),
        &format!("/ui/watch/comments?v={ID}&page=tok-2"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(!body.contains("<html"), "no layout shell: {body}");
    assert!(
        body.contains("class=\"comment\""),
        "the fragment carries the items: {body}"
    );
    assert!(body.contains("Load more"), "the next control: {body}");
    assert!(body.contains("page=tok-3"), "the next token: {body}");
}

#[tokio::test]
async fn watch_replies_fragment_returns_items() {
    let (status, _headers, body) = send(
        router(WatchTestExtractor),
        &format!("/ui/watch/replies?v={ID}&page=replies-1"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(!body.contains("<html"), "no layout shell: {body}");
    assert!(
        body.contains("class=\"comment\""),
        "the fragment carries the replies: {body}"
    );
    assert!(
        !body.contains("Load more"),
        "replies have no pagination: {body}"
    );
}

#[tokio::test]
async fn watch_fragment_errors_are_swappable_200() {
    let (status, _headers, body) = send(
        router(WatchTestExtractor),
        "/ui/watch/comments?v=not!valid&page=tok-2",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(!body.contains("<html"), "no layout shell: {body}");
    assert!(
        body.contains("class=\"error\""),
        "the swappable error box: {body}"
    );
    assert!(
        body.contains("temporarily unavailable"),
        "the friendly message: {body}"
    );

    let (status, _headers, _body) = send(
        router(WatchTestExtractor),
        &format!("/ui/watch/comments?v={ID}"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, _headers, _body) = send(
        router(WatchTestExtractor),
        &format!("/ui/watch/comments?v={ID}&page=broken"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, _headers, _body) = send(
        router(WatchTestExtractor),
        "/ui/watch/replies?v=not!valid&page=tok-2",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn watch_pages_carry_security_headers() {
    let (_status, headers, _body) =
        send(router(WatchTestExtractor), &format!("/ui/watch?v={ID}")).await;
    assert_security_headers(&headers);

    let (_status, headers, _body) = send(
        router(WatchTestExtractor),
        &format!("/ui/watch/comments?v={ID}&page=tok-2"),
    )
    .await;
    assert_security_headers(&headers);

    let (_status, headers, _body) = send(
        router(WatchTestExtractor),
        &format!("/ui/watch/replies?v={ID}&page=replies-1"),
    )
    .await;
    assert_security_headers(&headers);
}

#[tokio::test]
async fn watch_long_description_is_truncated() {
    let (status, _headers, body) = send(
        router(WatchTestExtractor),
        &format!("/ui/watch?v={ID_LONG}"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        body.contains("<details>"),
        "the expandable full text: {body}"
    );
    assert!(body.contains("Show more"), "the expand control: {body}");
    assert!(
        body.contains(&"x".repeat(1500)),
        "the full text in the details"
    );
}

/// The hover prefetch (prefetch-1) answers 204 for a video, even one the
/// extractor refuses, and 400 for a missing or malformed id; never a body.
#[tokio::test]
async fn prefetch_warms_quietly() {
    for id in [ID_LONG, ID_BOOM, ID_AGE] {
        let (status, _headers, body) =
            send(router(WatchTestExtractor), &format!("/ui/prefetch?v={id}")).await;
        assert_eq!(status, StatusCode::NO_CONTENT, "{id}");
        assert!(body.is_empty(), "{id}: {body}");
    }
    for path in [
        "/ui/prefetch",
        "/ui/prefetch?v=bad",
        "/ui/prefetch?v=../../etc",
    ] {
        let (status, _headers, _body) = send(router(WatchTestExtractor), path).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{path}");
    }
}
