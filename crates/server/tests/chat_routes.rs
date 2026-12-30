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

/// The API router with the fake connector behind the YouTube chat hub.
fn youtube_chat_router(hub: ChatHub) -> Router {
    let state = build_api_state(
        &ServerConfig::default(),
        common::StubExtractor,
        RelayConfig::default(),
        None,
    )
    .with_youtube_chat_hub(hub);
    api::router(state)
}

/// decisions-d: one client (here: the shared unknown address) holds at
/// most four chat streams, Twitch and YouTube together; the fifth gets
/// 429 with `Retry-After`, and a closed stream frees its slot.
#[tokio::test]
async fn a_client_holds_at_most_four_chat_streams() {
    let twitch: Arc<dyn ChatConnector> = Arc::<FakeConnector>::default();
    let youtube: Arc<dyn ChatConnector> = Arc::<FakeConnector>::default();
    let state = build_api_state(
        &ServerConfig::default(),
        common::StubExtractor,
        RelayConfig::default(),
        None,
    )
    .with_chat_hub(ChatHub::with_connector(twitch))
    .with_youtube_chat_hub(ChatHub::youtube_with_connector(youtube));
    let router = api::router(state);
    let mut open = Vec::new();
    for path in [
        "/x/chat/twitch/one",
        "/x/chat/twitch/two",
        "/x/chat/twitch/three",
        "/x/chat/youtube/dQw4w9WgXcQ",
    ] {
        let response = get(router.clone(), path).await;
        assert_eq!(
            response.status(),
            StatusCode::OK,
            "{path} is within the cap"
        );
        open.push(response);
    }
    let refused = get(router.clone(), "/x/chat/twitch/four").await;
    assert_eq!(
        refused.status(),
        StatusCode::TOO_MANY_REQUESTS,
        "the fifth stream is refused"
    );
    assert!(
        refused.headers().contains_key(header::RETRY_AFTER),
        "the refusal says when to retry"
    );
    drop(open.pop());
    let response = get(router, "/x/chat/twitch/four").await;
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "a closed stream gave its slot back"
    );
}

fn youtube_message() -> ChatEvent {
    let ChatEvent::Message(mut message) = message(":wave: :evil: hi") else {
        unreachable!("message() builds a Message")
    };
    message.emotes = vec![
        ChatEmote {
            id: "UCx/wave".to_owned(),
            start: 0,
            end: 5,
            url: Some("https://yt3.ggpht.com/wave=w24-h24".to_owned()),
        },
        ChatEmote {
            id: "UCx/evil".to_owned(),
            start: 7,
            end: 12,
            url: Some("https://evil.example.com/x.png".to_owned()),
        },
    ];
    ChatEvent::Message(message)
}

#[tokio::test]
async fn youtube_chat_streams_with_proxied_emoji() {
    let connector = Arc::<FakeConnector>::default();
    let shared: Arc<dyn ChatConnector> = connector.clone();
    let hub = ChatHub::youtube_with_connector(shared);
    let response = get(youtube_chat_router(hub), "/x/chat/youtube/dQw4w9WgXcQ").await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "text/event-stream"
    );
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    let upstream = connector.sender().await;
    upstream.send(youtube_message()).expect("fake stream alive");
    let text = read_until(response.into_body(), ":wave: :evil: hi").await;
    assert!(
        text.contains("/wave=w24-h24?host=yt3.ggpht.com"),
        "the emoji image is a proxy URL: {text}"
    );
    assert!(
        !text.contains("https://yt3.ggpht.com"),
        "no direct YouTube URL: {text}"
    );
    assert!(
        !text.contains("evil.example.com"),
        "unservable URL dropped: {text}"
    );
}

#[tokio::test]
async fn youtube_chat_keys_are_video_ids() {
    let connector = Arc::<FakeConnector>::default();
    let hub = ChatHub::youtube_with_connector(connector);
    let response = get(
        youtube_chat_router(hub.clone()),
        "/x/chat/youtube/not-an-id",
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let text = body_text(response.into_body()).await;
    assert!(text.contains("invalid video id"), "error body: {text}");
    // A Twitch login is not a video id, and the Twitch hub is separate.
    let response = get(youtube_chat_router(hub), "/x/chat/youtube/some_channel").await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn config_advertises_youtube_chat() {
    let hub = ChatHub::youtube_with_connector(Arc::<FakeConnector>::default());
    let response = get(youtube_chat_router(hub), "/config").await;
    let text = body_text(response.into_body()).await;
    assert!(text.contains("\"youtube-chat\""), "config: {text}");
}

/// The ids of up to five live videos from a real search (live items carry
/// no duration).
async fn live_video_ids() -> Vec<String> {
    use extractor::Extractor;
    let storage_dir = std::env::temp_dir().join(format!("renard-yt-chat-{}", std::process::id()));
    let extractor =
        extractor::RustyPipeExtractor::new(&storage_dir).expect("the extractor is created");
    let Ok(result) = extractor
        .search(
            "lofi hip hop radio live",
            model::search::SearchFilter::Videos,
        )
        .await
    else {
        return Vec::new();
    };
    result
        .items
        .into_iter()
        .filter_map(|item| match item {
            model::search::ContentItem::Stream(stream) if stream.duration <= 0 => stream.url,
            _ => None,
        })
        .filter_map(|url| {
            url.split("v=")
                .nth(1)
                .map(|id| id[..11.min(id.len())].to_owned())
        })
        .take(5)
        .collect()
}

/// Live: the real YouTube hub relays a live video's chat through the route,
/// with every emoji image proxied. Skips (passes with a note) when the
/// search finds no live video whose chat opens.
#[tokio::test]
#[ignore = "network: reads a live YouTube chat"]
async fn net_youtube_chat_route_relays_a_live_chat() {
    let ids = live_video_ids().await;
    for id in &ids {
        let response = get(
            youtube_chat_router(ChatHub::youtube()),
            &format!("/x/chat/youtube/{id}"),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let mut text = String::new();
        let stream = response.into_body().into_data_stream();
        tokio::pin!(stream);
        let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
        while !text.contains("\"message\"") && !text.contains("\"disconnected\"") {
            match tokio::time::timeout_at(deadline, stream.next()).await {
                Ok(Some(Ok(chunk))) => text.push_str(&String::from_utf8_lossy(&chunk)),
                _ => break,
            }
        }
        if !text.contains("\"message\"") {
            eprintln!("video {id}: no chat message: {text}");
            continue;
        }
        assert!(text.contains("\"connected\""), "connected first: {text}");
        assert!(
            !text.contains("https://yt3.ggpht.com") && !text.contains("https://yt4.ggpht.com"),
            "no direct YouTube image URL reaches the viewer: {text}"
        );
        return;
    }
    eprintln!("skipping: no live chat opened among {ids:?}");
}

/// Live: `/x/chat/youtube/replay/{id}` reads a finished stream's chat in
/// the Twitch-VOD-chat shape (messages with `offsetSeconds`, a cursor that
/// continues). Skips when the search finds no stream with a replay.
#[tokio::test]
#[ignore = "network: reads a YouTube chat replay"]
async fn net_youtube_chat_replay_route_pages() {
    use extractor::Extractor;
    let storage_dir = std::env::temp_dir().join(format!("renard-yt-replay-{}", std::process::id()));
    let extractor =
        extractor::RustyPipeExtractor::new(&storage_dir).expect("the extractor is created");
    let ids: Vec<String> = match extractor
        .search("live stream replay", model::search::SearchFilter::Videos)
        .await
    {
        Ok(result) => result
            .items
            .into_iter()
            .filter_map(|item| match item {
                model::search::ContentItem::Stream(stream) => stream.url,
                _ => None,
            })
            .filter_map(|url| {
                url.split("v=")
                    .nth(1)
                    .map(|id| id[..11.min(id.len())].to_owned())
            })
            .take(12)
            .collect(),
        Err(_) => Vec::new(),
    };
    let router = youtube_chat_router(ChatHub::youtube());
    for id in &ids {
        let response = get(
            router.clone(),
            &format!("/x/chat/youtube/replay/{id}?offset=0"),
        )
        .await;
        if response.status() != StatusCode::OK {
            continue;
        }
        let text = body_text(response.into_body()).await;
        let value: serde_json::Value = serde_json::from_str(&text).expect("JSON");
        let messages = value["messages"].as_array().expect("messages");
        if messages.is_empty() {
            continue;
        }
        assert!(messages[0]["offsetSeconds"].is_u64(), "{text}");
        assert!(messages[0]["text"].is_string());
        assert!(
            !text.contains("https://yt3.ggpht.com"),
            "no direct image URLs"
        );
        if let Some(cursor) = value["nextCursor"].as_str() {
            let response = get(
                router.clone(),
                &format!("/x/chat/youtube/replay/{id}?cursor={cursor}"),
            )
            .await;
            assert_eq!(response.status(), StatusCode::OK, "the cursor continues");
        }
        return;
    }
    eprintln!("skipping: no chat replay among {ids:?}");
}

#[tokio::test]
async fn youtube_replay_refuses_bad_input() {
    let router = youtube_chat_router(ChatHub::youtube_with_connector(
        Arc::<FakeConnector>::default(),
    ));
    let response = get(router.clone(), "/x/chat/youtube/replay/bad").await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let response = get(
        router.clone(),
        "/x/chat/youtube/replay/dQw4w9WgXcQ?offset=x",
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let response = get(router, "/x/chat/youtube/replay/dQw4w9WgXcQ?cursor=a%2Fb").await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}
