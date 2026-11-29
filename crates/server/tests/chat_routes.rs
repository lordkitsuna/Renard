//! Route tests for `GET /x/chat/twitch/{login}`: the SSE stream, the error
//! codes and the Piped-boundary check. All upstream chat traffic goes through
//! an injected fake connector — no network.

mod common;

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;

use api::ChatConnect;
use api::ChatConnector;
use api::ChatHub;
use api::ChatStream;
use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use futures_util::stream::StreamExt;
use model::chat::{ChatBadge, ChatEmote, ChatEvent, ChatMessage};
use relay::RelayConfig;
use server::app::build_api_state;
use server::server_config::ServerConfig;
use tokio::sync::mpsc::UnboundedSender;
use tower::ServiceExt;

/// A fake upstream: events pushed by the test until its sender is dropped.
struct FakeStream {
    events: tokio::sync::mpsc::UnboundedReceiver<ChatEvent>,
}

impl ChatStream for FakeStream {
    fn next_event(&mut self) -> Pin<Box<dyn Future<Output = Option<ChatEvent>> + Send + '_>> {
        Box::pin(self.events.recv())
    }
}

#[derive(Default)]
struct FakeConnector {
    senders: Mutex<Vec<UnboundedSender<ChatEvent>>>,
}

impl FakeConnector {
    /// The send-side of the first successful connection.
    async fn sender(&self) -> UnboundedSender<ChatEvent> {
        loop {
            {
                let senders = self.senders.lock().expect("fake connector lock");
                if let Some(sender) = senders.first() {
                    return sender.clone();
                }
            }
            tokio::task::yield_now().await;
        }
    }
}

impl ChatConnector for FakeConnector {
    fn connect(&self, _login: String) -> ChatConnect {
        // Everything touching `self` happens before the boxed future.
        let (sender, events) = tokio::sync::mpsc::unbounded_channel();
        self.senders
            .lock()
            .expect("fake connector lock")
            .push(sender);
        Box::pin(async { Ok(Box::new(FakeStream { events }) as Box<dyn ChatStream>) })
    }
}

/// The API router with the fake chat connector injected.
fn chat_router(hub: ChatHub) -> Router {
    let state = build_api_state(
        &ServerConfig::default(),
        common::StubExtractor,
        RelayConfig::default(),
        None,
    )
    .with_chat_hub(hub);
    api::router(state)
}

async fn get(router: Router, uri: &str) -> axum::http::Response<Body> {
    router
        .oneshot(
            Request::builder()
                .uri(uri)
                .body(Body::empty())
                .expect("request builds"),
        )
        .await
        .expect("request succeeds")
}

async fn body_text(body: Body) -> String {
    let bytes = tokio::time::timeout(Duration::from_secs(5), axum::body::to_bytes(body, 1 << 20))
        .await
        .expect("body arrives")
        .expect("body reads");
    String::from_utf8_lossy(&bytes).into_owned()
}

async fn read_until(body: Body, needle: &str) -> String {
    let mut text = String::new();
    let stream = body.into_data_stream();
    tokio::pin!(stream);
    while !text.contains(needle) {
        let chunk = tokio::time::timeout(Duration::from_secs(5), stream.next())
            .await
            .unwrap_or_else(|_| panic!("stream waits for {needle:?}"))
            .expect("stream open")
            .expect("chunk arrives");
        text.push_str(&String::from_utf8_lossy(&chunk));
    }
    text
}

fn message(text: &str) -> ChatEvent {
    ChatEvent::Message(ChatMessage {
        id: "m-1".to_owned(),
        ts_ms: 1700000000000,
        user_id: "42".to_owned(),
        login: "tester".to_owned(),
        display_name: "Tester".to_owned(),
        color: Some("#ff0000".to_owned()),
        badges: vec![ChatBadge {
            name: "subscriber".to_owned(),
            version: "1".to_owned(),
        }],
        text: text.to_owned(),
        emotes: vec![ChatEmote {
            id: "66925".to_owned(),
            start: 0,
            end: 4,
            url: None,
        }],
        reply_to: None,
        is_action: false,
    })
}

#[tokio::test]
async fn sse_stream_delivers_the_injected_event() {
    let connector = Arc::<FakeConnector>::default();
    let shared: Arc<dyn ChatConnector> = connector.clone();
    let hub = ChatHub::with_connector(shared);
    let response = get(chat_router(hub), "/x/chat/twitch/some_channel").await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "text/event-stream",
        "the response is an event stream"
    );
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    assert_eq!(response.headers()["x-accel-buffering"], "no");

    // The hub announces the (fake) connection before any upstream event.
    let head = read_until(response.into_body(), "event: chat").await;
    assert!(head.contains("event: chat"), "chat event type: {head}");
    assert!(head.contains("connected"), "connected announced: {head}");
}

#[tokio::test]
async fn sse_stream_carries_injected_messages_as_json() {
    let connector = Arc::<FakeConnector>::default();
    let shared: Arc<dyn ChatConnector> = connector.clone();
    let hub = ChatHub::with_connector(shared);
    let response = get(chat_router(hub), "/x/chat/twitch/chan").await;
    assert_eq!(response.status(), StatusCode::OK);
    // The request attached the viewer; now the fake upstream can speak.
    let upstream = connector.sender().await;
    upstream
        .send(message("hello chat"))
        .expect("fake stream alive");
    let text = read_until(response.into_body(), "\"hello chat\"").await;
    assert!(
        text.contains("event: chat"),
        "framed as a chat event: {text}"
    );
    assert!(
        text.contains("\"displayName\":\"Tester\"") && text.contains("\"isAction\":false"),
        "camelCase ChatEvent JSON: {text}"
    );
}

#[tokio::test]
async fn invalid_login_is_400() {
    let hub = ChatHub::with_connector(Arc::<FakeConnector>::default());
    let response = get(chat_router(hub), "/x/chat/twitch/bad-login").await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let text = body_text(response.into_body()).await;
    assert!(text.contains("invalid channel login"), "error body: {text}");
}

#[tokio::test]
async fn over_channel_cap_is_503() {
    // Must match `CHAT_MAX_CHANNELS` in the api crate's chat hub.
    const CHANNEL_CAP: usize = 50;
    let connector = Arc::<FakeConnector>::default();
    let shared: Arc<dyn ChatConnector> = connector.clone();
    let hub = ChatHub::with_connector(shared);
    // Saturate the channel cap before the request; the viewers stay attached.
    let _viewers: Vec<_> = (0..CHANNEL_CAP)
        .map(|index| hub.subscribe(&format!("ch{index}")).expect("under the cap"))
        .collect();
    let response = get(chat_router(hub), "/x/chat/twitch/overflow").await;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    let text = body_text(response.into_body()).await;
    assert!(
        text.contains("too many watched channels"),
        "error body: {text}"
    );
}

#[tokio::test]
async fn chat_is_absent_from_the_piped_routes() {
    let hub = ChatHub::with_connector(Arc::<FakeConnector>::default());
    // The Piped-compatible surface must not know about Twitch chat.
    for uri in ["/chat/twitch/some_channel", "/channels/twitch/some_channel"] {
        let response = get(chat_router(hub.clone()), uri).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{uri} stays 404");
    }
}
