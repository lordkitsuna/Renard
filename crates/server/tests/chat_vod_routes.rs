//! Route tests for `GET /x/chat/twitch/vod/{id}`: the camelCase replay
//! shape with `offsetSeconds`, cursor/offset resolution, input rejection,
//! upstream error mapping and the shared page cache. The Twitch call is
//! replaced by a fake [`api::VodChatSource`] — no network.

mod common;

use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use api::SourceError;
use api::VodChatComment;
use api::VodChatFetch;
use api::VodChatPage;
use api::VodChatSource;
use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use model::chat::{ChatBadge, ChatEmote, ChatMessage};
use relay::RelayConfig;
use server::app::build_api_state;
use server::server_config::ServerConfig;
use tower::ServiceExt;

/// A fake VOD chat source: echoes the requested anchor back as a single
/// comment, records every anchor, and can fail on demand.
struct FakeSource {
    calls: Arc<AtomicUsize>,
    anchors: Arc<Mutex<Vec<i64>>>,
    /// `None` = succeed; otherwise this upstream error is produced.
    failure: Option<Failure>,
}

/// Which upstream error the fake produces (SourceError is not Clone).
#[derive(Clone, Copy)]
enum Failure {
    NotFound,
    Other,
}

impl FakeSource {
    fn new() -> Self {
        Self {
            calls: Arc::new(AtomicUsize::new(0)),
            anchors: Arc::new(Mutex::new(Vec::new())),
            failure: None,
        }
    }

    fn with_failure(failure: Failure) -> Self {
        Self {
            calls: Arc::new(AtomicUsize::new(0)),
            anchors: Arc::new(Mutex::new(Vec::new())),
            failure: Some(failure),
        }
    }
}

impl VodChatSource for FakeSource {
    fn vod_chat(&self, _vod_id: String, offset_seconds: i64) -> VodChatFetch {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.anchors
            .lock()
            .expect("no poisoned locks")
            .push(offset_seconds);
        let failure = self.failure;
        Box::pin(async move {
            if let Some(failure) = failure {
                return Err(match failure {
                    Failure::NotFound => SourceError::NotFound,
                    Failure::Other => SourceError::Other("upstream exploded".to_string()),
                });
            }
            Ok(VodChatPage {
                comments: vec![VodChatComment {
                    message: ChatMessage {
                        id: format!("msg-{offset_seconds}"),
                        ts_ms: 0,
                        user_id: "42".to_string(),
                        login: "tester".to_string(),
                        display_name: "Tester".to_string(),
                        color: Some("#ff0000".to_string()),
                        badges: vec![ChatBadge {
                            name: "subscriber".to_string(),
                            version: "1".to_string(),
                        }],
                        text: format!("hello at {offset_seconds}"),
                        emotes: vec![ChatEmote {
                            id: "66914".to_string(),
                            start: 0,
                            end: 3,
                            url: None,
                        }],
                        reply_to: None,
                        is_action: false,
                    },
                    offset_seconds,
                }],
                next_cursor: Some(format!("o{}", offset_seconds + 600)),
            })
        })
    }
}

fn vod_chat_router(source: FakeSource) -> Router {
    let state = build_api_state(
        &ServerConfig::default(),
        common::StubExtractor,
        RelayConfig::default(),
        None,
    )
    .with_vod_chat(Arc::new(source));
    api::router(state)
}

async fn get(router: Router, uri: &str) -> (StatusCode, serde_json::Value) {
    let response = router
        .oneshot(
            Request::builder()
                .uri(uri)
                .body(Body::empty())
                .expect("request builds"),
        )
        .await
        .expect("request succeeds");
    let status = response.status();
    let bytes = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        axum::body::to_bytes(response.into_body(), 1 << 20),
    )
    .await
    .expect("body arrives")
    .expect("body reads");
    let value = serde_json::from_slice(&bytes).expect("the body is JSON");
    (status, value)
}

#[tokio::test]
async fn vod_chat_offset_page_shape() {
    let source = FakeSource::new();
    let router = vod_chat_router(source);
    let response = router
        .oneshot(
            Request::builder()
                .uri("/x/chat/twitch/vod/100?offset=42")
                .body(Body::empty())
                .expect("request builds"),
        )
        .await
        .expect("request succeeds");
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()[header::CACHE_CONTROL],
        "no-store",
        "caching lives server-side, not in nginx"
    );
    let bytes = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        axum::body::to_bytes(response.into_body(), 1 << 20),
    )
    .await
    .expect("body arrives")
    .expect("body reads");
    let body: serde_json::Value = serde_json::from_slice(&bytes).expect("JSON body");
    let messages = body["messages"].as_array().expect("messages is a list");
    assert_eq!(messages.len(), 1);
    let message = &messages[0];
    assert_eq!(message["offsetSeconds"], serde_json::json!(42));
    assert_eq!(message["login"], "tester");
    assert_eq!(message["displayName"], "Tester");
    assert_eq!(
        message["tsMs"],
        serde_json::json!(0),
        "replay has no wall clock"
    );
    assert_eq!(message["badges"][0]["name"], "subscriber");
    assert_eq!(message["emotes"][0]["start"], serde_json::json!(0));
    assert_eq!(
        body["nextCursor"], "o642",
        "the next page cursor is surfaced"
    );
}

#[tokio::test]
async fn vod_chat_resolves_offset_and_cursor_anchors() {
    let source = FakeSource::new();
    let anchors = Arc::clone(&source.anchors);
    let router = vod_chat_router(source);
    for (uri, expected) in [
        ("/x/chat/twitch/vod/100?offset=90", 90),
        ("/x/chat/twitch/vod/100?cursor=o1234", 1234),
        ("/x/chat/twitch/vod/100?cursor=o1234&x=1", 1234),
    ] {
        let (status, _) = get(router.clone(), uri).await;
        assert_eq!(status, StatusCode::OK, "{uri} answers 200");
        let seen = anchors.lock().expect("no poisoned locks").clone();
        assert_eq!(
            *seen.last().expect("the fake was called"),
            expected,
            "{uri} resolves to this anchor"
        );
    }
}

#[tokio::test]
async fn vod_chat_rejects_bad_input() {
    let router = vod_chat_router(FakeSource::new());
    for uri in [
        "/x/chat/twitch/vod/not-a-number",
        "/x/chat/twitch/vod/100?offset=-5",
        "/x/chat/twitch/vod/100?offset=172801",
        "/x/chat/twitch/vod/100?cursor=zz",
        "/x/chat/twitch/vod/100?offset=10&cursor=o10",
    ] {
        let (status, body) = get(router.clone(), uri).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri} answers 400");
        assert!(
            body.get("error").is_some(),
            "{uri} error body mentions the problem: {body}"
        );
    }
}

#[tokio::test]
async fn vod_chat_maps_upstream_errors() {
    let router = vod_chat_router(FakeSource::with_failure(Failure::NotFound));
    let (status, body) = get(router, "/x/chat/twitch/vod/100").await;
    assert_eq!(status, StatusCode::NOT_FOUND, "a gone vod is 404");
    assert_eq!(body["message"], "vod not found");

    let router = vod_chat_router(FakeSource::with_failure(Failure::Other));
    let (status, body) = get(router, "/x/chat/twitch/vod/100").await;
    assert_eq!(status, StatusCode::BAD_GATEWAY, "upstream trouble is 502");
    assert!(
        body["message"]
            .as_str()
            .is_some_and(|text| text.contains("upstream exploded")),
        "the upstream detail surfaces: {body}"
    );
}

#[tokio::test]
async fn vod_chat_cache_skips_the_second_fetch() {
    let source = FakeSource::new();
    let calls = Arc::clone(&source.calls);
    let router = vod_chat_router(source);
    let first = get(router.clone(), "/x/chat/twitch/vod/100?offset=30").await;
    let second = get(router.clone(), "/x/chat/twitch/vod/100?offset=40").await;
    assert_eq!(first.1, second.1, "the bucket serves the same page");
    assert_eq!(
        calls.load(Ordering::SeqCst),
        1,
        "the second request hits the page cache"
    );
}

#[tokio::test]
async fn vod_chat_never_answers_on_piped_paths() {
    let router = vod_chat_router(FakeSource::new());
    for uri in [
        "/api/v1/channels/twitter/chat/twitch/vod/100",
        "/api/v1/chat/twitch/vod/100",
    ] {
        let response = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri(uri)
                    .body(Body::empty())
                    .expect("request builds"),
            )
            .await
            .expect("request succeeds");
        assert_eq!(
            response.status(),
            StatusCode::NOT_FOUND,
            "{uri} is not routed"
        );
    }
}
