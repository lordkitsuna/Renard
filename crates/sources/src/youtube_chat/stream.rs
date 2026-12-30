//! The poll loop and its handle.
//!
//! Delivery is a bounded `tokio::sync::mpsc` channel like the Twitch reader:
//! [`YoutubeChat`] queues events until read and aborts the loop on drop.
//! The loop itself is generic over [`ChatTransport`] so tests can fake the
//! wire without a network.

use std::collections::HashSet;
use std::sync::Arc;

use model::chat::{ChatClearance, ChatEvent};
use serde_json::Value;
use tokio::sync::mpsc;

use super::YoutubeChatError;
use super::parse::{Continuation, ContinuationKind, STREAM_ENDED_REASON, parse_actions};
use super::transport::ChatTransport;

/// Chat events buffered while the consumer is busy (same as the Twitch
/// reader).
const EVENT_BUFFER: usize = 256;

/// How many message ids the de-duplication set remembers before it is
/// reset. YouTube repeats seed messages in the first delta, and a reset
/// at most lets a few old messages through after a very long stream.
const MAX_SEEN_IDS: usize = 4096;

/// The live/replay endpoints keyed by continuation kind.
const LIVE_ENDPOINT: &str = "live_chat/get_live_chat";
const REPLAY_ENDPOINT: &str = "live_chat/get_live_chat_replay";

/// A running anonymous chat reader; events are queued until read.
#[derive(Debug)]
pub struct YoutubeChat {
    events: mpsc::Receiver<ChatEvent>,
    poller: tokio::task::JoinHandle<()>,
}

impl YoutubeChat {
    /// Returns the next event, or `None` once the stream has ended (after
    /// the final [`ChatEvent::Disconnected`]).
    pub async fn next_event(&mut self) -> Option<ChatEvent> {
        self.events.recv().await
    }

    /// Stops the poll loop immediately.
    pub fn close(self) {
        drop(self);
    }
}

impl Drop for YoutubeChat {
    fn drop(&mut self) {
        self.poller.abort();
    }
}

/// Starts the poll loop on `transport`: the first event is
/// [`ChatEvent::Connected`], then the `seed` batch (already parsed from the
/// page), then one delta per poll until YouTube stops handing out a
/// continuation (stream ended) or a poll fails.
pub(crate) fn spawn_reader<T: ChatTransport + ?Sized + 'static>(
    transport: Arc<T>,
    seed: Vec<ChatEvent>,
    continuation: Continuation,
    visitor_data: Option<String>,
) -> YoutubeChat {
    let (events_tx, events_rx) = mpsc::channel::<ChatEvent>(EVENT_BUFFER);
    let poller = tokio::spawn(async move {
        poll_loop(transport, seed, continuation, visitor_data, events_tx).await;
    });
    YoutubeChat {
        events: events_rx,
        poller,
    }
}

/// One poll round: the events to deliver and the continuation to use next
/// (`None` cleanly ends the stream).
struct PollOutcome {
    events: Vec<ChatEvent>,
    next: Option<Continuation>,
}

/// Loop-local state: seen ids and whether the next request is the first.
struct PollState {
    seen: HashSet<String>,
    first_poll: bool,
}

impl PollState {
    fn new() -> Self {
        Self {
            seen: HashSet::new(),
            first_poll: true,
        }
    }

    /// Keeps the event if it is not a repeat of an id we already delivered.
    /// Events without an id (Connected, notices, room state) always pass.
    fn accept(&mut self, event: &ChatEvent) -> bool {
        // Removals get their own key space: a removal carries the id of the
        // message it removes, which is already in the set.
        let key = match event {
            ChatEvent::Message(message) if !message.id.is_empty() => message.id.clone(),
            ChatEvent::ClearMsg(ChatClearance {
                message_id: Some(id),
                ..
            }) if !id.is_empty() => format!("removed:{id}"),
            ChatEvent::ClearChat(ChatClearance {
                login: Some(login), ..
            }) => format!("author:{login}"),
            _ => return true,
        };
        if self.seen.len() >= MAX_SEEN_IDS {
            self.seen.clear();
        }
        self.seen.insert(key)
    }
}

/// Runs the poll loop until the stream ends, a poll fails, or the consumer
/// is dropped. Failures and the clean end both surface as `Disconnected`.
async fn poll_loop<T: ChatTransport + ?Sized>(
    transport: Arc<T>,
    seed: Vec<ChatEvent>,
    mut continuation: Continuation,
    visitor_data: Option<String>,
    events: mpsc::Sender<ChatEvent>,
) {
    let mut state = PollState::new();
    if events.send(ChatEvent::Connected).await.is_err() {
        return;
    }
    for event in seed {
        if state.accept(&event) && events.send(event).await.is_err() {
            return;
        }
    }
    loop {
        let outcome = match poll_once(&transport, &mut state, &continuation, &visitor_data).await {
            Ok(outcome) => outcome,
            Err(err) => {
                let _ = events
                    .send(ChatEvent::Disconnected {
                        reason: err.to_string(),
                    })
                    .await;
                return;
            }
        };
        for event in outcome.events {
            if events.send(event).await.is_err() {
                return;
            }
        }
        let Some(next) = outcome.next else {
            let _ = events
                .send(ChatEvent::Disconnected {
                    reason: STREAM_ENDED_REASON.to_owned(),
                })
                .await;
            return;
        };
        continuation = next;
        tokio::time::sleep(continuation.timeout()).await;
    }
}

/// POSTs one poll and parses the response, dropping repeats.
async fn poll_once<T: ChatTransport + ?Sized>(
    transport: &Arc<T>,
    state: &mut PollState,
    continuation: &Continuation,
    visitor_data: &Option<String>,
) -> Result<PollOutcome, YoutubeChatError> {
    let endpoint = match continuation.kind {
        ContinuationKind::Live => LIVE_ENDPOINT,
        ContinuationKind::Replay => REPLAY_ENDPOINT,
    };
    let mut body = super::transport::context(visitor_data.as_deref());
    body["continuation"] = Value::String(continuation.token.clone());
    if continuation.kind == ContinuationKind::Replay && state.first_poll {
        // The token carries the position from then on; the offset is only
        // needed to start reading at the beginning.
        body["currentPlayerState"] = serde_json::json!({ "playerOffsetMs": 0 });
    }
    state.first_poll = false;
    let response = transport.post_json(endpoint, &body).await?;
    let (parsed, next) = parse_actions(&response);
    let mut delivered = Vec::with_capacity(parsed.len());
    for event in parsed {
        if state.accept(&event) {
            delivered.push(event);
        }
    }
    Ok(PollOutcome {
        events: delivered,
        next,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::youtube_chat::parse::MAX_POLL_MS;
    use serde_json::json;
    use std::collections::VecDeque;
    use std::sync::Mutex;
    use std::time::Duration;

    /// Records every request and replays canned responses.
    struct FakeTransport {
        responses: Mutex<VecDeque<Result<Value, YoutubeChatError>>>,
        requests: Mutex<Vec<(String, Value)>>,
    }

    impl FakeTransport {
        fn new(responses: Vec<Result<Value, YoutubeChatError>>) -> Arc<Self> {
            Arc::new(Self {
                responses: Mutex::new(responses.into()),
                requests: Mutex::new(Vec::new()),
            })
        }

        fn requests(&self) -> Vec<(String, Value)> {
            self.requests.lock().expect("lock").clone()
        }
    }

    impl ChatTransport for FakeTransport {
        async fn post_json(&self, endpoint: &str, body: &Value) -> Result<Value, YoutubeChatError> {
            self.requests
                .lock()
                .expect("lock")
                .push((endpoint.to_owned(), body.clone()));
            let next = self.responses.lock().expect("lock").pop_front();
            match next {
                Some(result) => result,
                None => Err(YoutubeChatError::Other("no canned response".to_owned())),
            }
        }

        async fn yt_initial_data(
            &self,
            _path: &str,
            _query: &str,
        ) -> Result<Value, YoutubeChatError> {
            Err(YoutubeChatError::Other("unused".to_owned()))
        }
    }

    fn live_continuation(token: &str) -> Continuation {
        Continuation {
            token: token.to_owned(),
            timeout_ms: 500,
            kind: ContinuationKind::Live,
        }
    }

    fn delta(token: Option<&str>, message_id: &str) -> Value {
        let continuations = match token {
            Some(token) => vec![json!({
                "invalidationContinuationData": { "continuation": token, "timeoutMs": 500 }
            })],
            None => Vec::new(),
        };
        json!({
            "continuationContents": { "liveChatContinuation": {
                "actions": [{ "addChatItemAction": { "item": {
                    "liveChatTextMessageRenderer": {
                        "id": message_id,
                        "timestampUsec": "1700000000000000",
                        "authorName": { "simpleText": "Alice" },
                        "authorExternalChannelId": "UC1",
                        "message": { "runs": [{ "text": "hi" }] }
                    }
                }}}],
                "continuations": continuations
            }}
        })
    }

    async fn drain(chat: &mut YoutubeChat, cap: usize) -> Vec<ChatEvent> {
        let mut got = Vec::new();
        for _ in 0..cap {
            match tokio::time::timeout(Duration::from_secs(5), chat.next_event()).await {
                Ok(Some(event)) => got.push(event),
                _ => break,
            }
        }
        got
    }

    #[tokio::test]
    async fn dedupes_repeated_ids_and_ends_on_last_page() {
        let fake = FakeTransport::new(vec![Ok(delta(Some("t2"), "m1")), Ok(delta(None, "m1"))]);
        let mut chat = spawn_reader(Arc::clone(&fake), Vec::new(), live_continuation("t1"), None);
        let got = drain(&mut chat, 4).await;
        assert_eq!(got.len(), 3, "connected, one message, disconnected");
        assert_eq!(got[0], ChatEvent::Connected);
        let message_id = match &got[1] {
            ChatEvent::Message(message) => message.id.clone(),
            other => panic!("expected a message, got {other:?}"),
        };
        assert_eq!(message_id, "m1", "the repeat in page two is dropped");
        assert_eq!(
            got[2],
            ChatEvent::Disconnected {
                reason: "stream ended".to_owned()
            }
        );
        assert!(chat.next_event().await.is_none(), "the stream then closes");
        let requests = fake.requests();
        assert_eq!(requests.len(), 2, "one poll per continuation");
        assert_eq!(requests[0].0, LIVE_ENDPOINT);
        assert_eq!(requests[0].1["continuation"], "t1");
        assert_eq!(requests[1].1["continuation"], "t2");
    }

    #[tokio::test]
    async fn seed_messages_are_not_repeated_by_the_first_delta() {
        let seed = parse_actions(&delta(None, "m1")).0;
        assert_eq!(seed.len(), 1, "fixture yields one message");
        let fake = FakeTransport::new(vec![Ok(delta(None, "m1"))]);
        let mut chat = spawn_reader(Arc::clone(&fake), seed, live_continuation("t1"), None);
        let got = drain(&mut chat, 4).await;
        let messages = got
            .iter()
            .filter(|event| matches!(event, ChatEvent::Message(_)))
            .count();
        assert_eq!(messages, 1, "the seed message survives exactly once");
    }

    #[test]
    fn removal_of_a_delivered_message_is_delivered() {
        let mut state = PollState::new();
        let message = parse_actions(&delta(None, "m1")).0.remove(0);
        assert!(state.accept(&message), "the message is new");
        let removal = ChatEvent::ClearMsg(ChatClearance {
            login: None,
            message_id: Some("m1".to_owned()),
            duration_secs: None,
        });
        assert!(state.accept(&removal), "its removal is not a repeat");
        assert!(!state.accept(&removal), "a repeated removal is dropped");
    }

    #[tokio::test]
    async fn poll_failure_ends_the_stream_with_the_reason() {
        let fake = FakeTransport::new(vec![Err(YoutubeChatError::Throttled)]);
        let mut chat = spawn_reader(Arc::clone(&fake), Vec::new(), live_continuation("t1"), None);
        let got = drain(&mut chat, 3).await;
        assert_eq!(got.len(), 2, "connected, then disconnected");
        assert_eq!(
            got[1],
            ChatEvent::Disconnected {
                reason: "source is throttling the server; try again later".to_owned()
            }
        );
    }

    /// Same page, but the continuation is the replay flavour so the loop
    /// stays on the replay endpoint.
    fn replay_page(message_id: &str) -> Value {
        let mut page = delta(Some("r2"), message_id);
        let entries = page
            .pointer_mut("/continuationContents/liveChatContinuation/continuations")
            .and_then(Value::as_array_mut)
            .expect("delta carries one continuation");
        entries[0] = json!({ "liveChatReplayContinuationData": {
            "continuation": "r2", "timeUntilLastMessageMsec": 500 } });
        page
    }

    #[tokio::test]
    async fn replay_polls_the_replay_endpoint_with_an_initial_offset() {
        let fake = FakeTransport::new(vec![Ok(replay_page("m1")), Ok(delta(None, "m2"))]);
        let continuation = Continuation {
            token: "r1".to_owned(),
            timeout_ms: 500,
            kind: ContinuationKind::Replay,
        };
        let mut chat = spawn_reader(Arc::clone(&fake), Vec::new(), continuation, None);
        // Drain through the end so the second poll has actually run.
        let _ = drain(&mut chat, 4).await;
        let requests = fake.requests();
        assert_eq!(requests.len(), 2, "the fake runs out after two polls");
        assert_eq!(requests[0].0, REPLAY_ENDPOINT);
        assert_eq!(requests[0].1["currentPlayerState"]["playerOffsetMs"], 0);
        assert_eq!(
            requests[1].0, REPLAY_ENDPOINT,
            "stays on the replay endpoint"
        );
        assert!(
            requests[1].1.get("currentPlayerState").is_none(),
            "the continuation carries the position after the first poll"
        );
    }

    #[tokio::test]
    async fn poll_delay_is_clamped_to_the_allowed_window() {
        let short = parse_actions(&delta(Some("t2"), "m1"))
            .1
            .expect("continuation");
        assert_eq!(short.timeout(), Duration::from_millis(500));
        let huge = json!({
            "continuationContents": { "liveChatContinuation": {
                "actions": [],
                "continuations": [{
                    "invalidationContinuationData": { "continuation": "t2", "timeoutMs": 86_400_000 }
                }]
            }}
        });
        let clamped = parse_actions(&huge).1.expect("continuation");
        assert_eq!(clamped.timeout_ms, MAX_POLL_MS, "clamped to the ceiling");
    }

    #[tokio::test]
    async fn drop_stops_the_poll_loop() {
        let fake = FakeTransport::new(Vec::new());
        let chat = spawn_reader(Arc::clone(&fake), Vec::new(), live_continuation("t1"), None);
        chat.close();
        let polls = fake.requests().len();
        assert!(polls <= 1, "at most the in-flight poll runs after close");
    }
}
