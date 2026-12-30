//! Opening a chat: video-id validation, the anonymous page bootstrap, and
//! error classification (disabled / not live / no replay / members-only).
//!
//! The bootstrap pages (`/live_chat?v=` for live, `/watch?v=` for replay)
//! carry a `liveChatRenderer` whose seed actions and continuation token
//! start the [`super::stream`] poll loop. When the renderer is missing the
//! page's own human-readable message decides which error to report.

use serde_json::Value;

use super::YoutubeChat;
use super::YoutubeChatError;
use super::parse::{ContinuationKind, parse_actions};
use super::stream::spawn_reader;
use super::transport::{ChatTransport, HttpTransport};
use std::sync::Arc;

/// YouTube video ids are exactly this long.
const VIDEO_ID_LEN: usize = 11;

/// How many characters of page text the classifier reads.
const CLASSIFY_TEXT_BUDGET: usize = 8_192;

/// The seed batch of a replay is empty; the poll loop fetches everything.
const EMPTY_SEED: Vec<model::chat::ChatEvent> = Vec::new();

/// innertube search filter: videos currently live.
#[cfg(test)]
const LIVE_SEARCH_PARAMS: &str = "EgJAAQ%3D%3D";

/// innertube search filter: recent uploads (finished streams live here).
#[cfg(test)]
const REPLAY_SEARCH_PARAMS: &str = "EgJIBAE%3D";

/// Where a chat replay starts reading: the watch page token and the
/// visitor data its requests echo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplayStart {
    /// The replay token of the watch page.
    pub token: String,
    /// The seek token of the first replay page (reads from any offset).
    pub seek_token: Option<String>,
    /// The page's visitor data.
    pub visitor_data: Option<String>,
}

/// Where to read a replay page from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplayAt<'a> {
    /// This many milliseconds into the video.
    Offset(u64),
    /// Right after the page whose cursor this is.
    Cursor(&'a str),
}

/// One page of a chat replay.
#[derive(Debug, Clone, PartialEq)]
pub struct ReplayPage {
    /// The events with their offsets into the video, in milliseconds.
    pub items: Vec<(u64, model::chat::ChatEvent)>,
    /// The cursor of the next page; `None` at the end of the replay.
    pub next: Option<String>,
}

/// Opens anonymous YouTube live chats and chat replays.
#[derive(Debug, Clone)]
pub struct YoutubeChatClient {
    transport: Arc<HttpTransport>,
}

impl YoutubeChatClient {
    /// Builds the client (one pooled HTTP client, shared by all chats).
    pub fn new() -> Result<Self, YoutubeChatError> {
        Ok(Self {
            transport: Arc::new(HttpTransport::new()?),
        })
    }

    /// Opens the live chat of `video_id`.
    ///
    /// The first event of the returned reader is [`model::chat::ChatEvent::Connected`],
    /// followed by a seed batch of recent messages. Errors:
    /// [`YoutubeChatError::InvalidVideoId`] without touching the network,
    /// `NotFound`, `ChatDisabled`, `NotLive` or `MembersOnly` depending on
    /// what the page says about this video.
    pub async fn open(&self, video_id: &str) -> Result<YoutubeChat, YoutubeChatError> {
        let (renderer, visitor_data) = self.bootstrap("/live_chat", video_id).await?;
        let (seed, continuation) = parse_actions(&renderer);
        match continuation {
            Some(continuation) if continuation.kind == ContinuationKind::Live => Ok(spawn_reader(
                Arc::clone(&self.transport),
                seed,
                continuation,
                visitor_data,
            )),
            _ => Err(classify(&renderer, YoutubeChatError::NotLive)),
        }
    }

    /// Opens the chat replay of a finished stream `video_id`.
    ///
    /// Reads from the start of the recording; the poll loop walks the
    /// replay forward. Errors like [`Self::open`] plus
    /// [`YoutubeChatError::NoReplay`] when the video has no (or a still
    /// live) chat.
    pub async fn open_replay(&self, video_id: &str) -> Result<YoutubeChat, YoutubeChatError> {
        let (renderer, visitor_data) = self.bootstrap("/watch", video_id).await?;
        let (_, continuation) = parse_actions(&renderer);
        match continuation {
            Some(continuation) if continuation.kind == ContinuationKind::Replay => {
                Ok(spawn_reader(
                    Arc::clone(&self.transport),
                    EMPTY_SEED,
                    continuation,
                    visitor_data,
                ))
            }
            _ => Err(classify(&renderer, YoutubeChatError::NoReplay)),
        }
    }

    /// The start of the chat replay of a finished stream: the watch page's
    /// replay token (and visitor data), from which [`Self::replay_page`]
    /// reads at any offset. Errors like [`Self::open_replay`].
    pub async fn replay_start(&self, video_id: &str) -> Result<ReplayStart, YoutubeChatError> {
        use super::transport::{ChatTransport, context};
        validate_video_id(video_id)?;
        // The innertube `next` answer carries the same chat renderer as the
        // watch page, without the page fetch that cloud addresses get
        // bot-checked on.
        let mut body = context(None);
        body["videoId"] = Value::String(video_id.to_owned());
        let page = self.transport.post_json("next", &body).await?;
        let visitor_data = page
            .pointer("/responseContext/visitorData")
            .and_then(Value::as_str)
            .filter(|data| !data.is_empty())
            .map(str::to_owned);
        // Without a renderer the page itself is classified: move it, not a copy.
        let renderer = find_renderer(&page, "liveChatRenderer").cloned();
        let renderer = renderer.unwrap_or(page);
        let Some(token) = replay_token(&renderer) else {
            return Err(classify(&renderer, YoutubeChatError::NoReplay));
        };
        // The first page carries the seek token that reads from any offset.
        let mut body = context(visitor_data.as_deref());
        body["continuation"] = Value::String(token.clone());
        body["currentPlayerState"] = serde_json::json!({ "playerOffsetMs": "0" });
        let first = self
            .transport
            .post_json("live_chat/get_live_chat_replay", &body)
            .await?;
        Ok(ReplayStart {
            seek_token: super::parse::replay_seek_token(&first),
            token,
            visitor_data,
        })
    }

    /// One page of a chat replay: from `at` (an offset into the video, or
    /// the cursor of the previous page), every event with its offset in
    /// milliseconds, and the cursor of the page after it (`None` at the
    /// end).
    pub async fn replay_page(
        &self,
        start: &ReplayStart,
        at: ReplayAt<'_>,
    ) -> Result<ReplayPage, YoutubeChatError> {
        use super::transport::{ChatTransport, context};
        let mut body = context(start.visitor_data.as_deref());
        match at {
            ReplayAt::Offset(ms) => {
                let token = start.seek_token.as_ref().unwrap_or(&start.token);
                body["continuation"] = Value::String(token.clone());
                body["currentPlayerState"] =
                    serde_json::json!({ "playerOffsetMs": ms.to_string() });
            }
            ReplayAt::Cursor(cursor) => {
                body["continuation"] = Value::String(cursor.to_owned());
            }
        }
        let response = self
            .transport
            .post_json("live_chat/get_live_chat_replay", &body)
            .await?;
        let (items, next) = super::parse::parse_replay_actions(&response);
        Ok(ReplayPage {
            items,
            next: next
                .filter(|next| next.kind == ContinuationKind::Replay)
                .map(|next| next.token),
        })
    }

    /// Fetches the bootstrap page and extracts the chat renderer plus the
    /// page's visitor data (which the poll requests echo back).
    async fn bootstrap(
        &self,
        path: &str,
        video_id: &str,
    ) -> Result<(Value, Option<String>), YoutubeChatError> {
        validate_video_id(video_id)?;
        let page = self
            .transport
            .yt_initial_data(path, &format!("v={video_id}"))
            .await?;
        let visitor_data = page
            .get("visitorData")
            .and_then(Value::as_str)
            .filter(|data| !data.is_empty())
            .map(str::to_owned);
        // Without a renderer the page itself is classified: move it, not a copy.
        let renderer = find_renderer(&page, "liveChatRenderer").cloned();
        let renderer = renderer.unwrap_or(page);
        Ok((renderer, visitor_data))
    }

    /// Video ids of the first search hits for `query` under an innertube
    /// filter (`params`); used by the network tests to find live streams
    /// and finished broadcasts at run time.
    #[cfg(test)]
    async fn search_video_ids(
        &self,
        query: &str,
        params: &str,
    ) -> Result<Vec<String>, YoutubeChatError> {
        use super::transport::context;
        let mut body = context(None);
        body["query"] = Value::String(query.to_owned());
        body["params"] = Value::String(params.to_owned());
        let response = self.transport.post_json("search", &body).await?;
        let mut ids = Vec::new();
        collect_video_ids(&response, &mut ids);
        Ok(ids)
    }
}

/// Rejects ids that are not the canonical 11 id characters, so a hostile
/// id can never steer the page path or query.
fn validate_video_id(video_id: &str) -> Result<(), YoutubeChatError> {
    let ok = video_id.len() == VIDEO_ID_LEN
        && video_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_');
    if ok {
        Ok(())
    } else {
        Err(YoutubeChatError::InvalidVideoId)
    }
}

/// The first value stored under `key` anywhere in the tree (the page JSON
/// nests the chat renderer at paths that differ between page versions).
fn find_renderer<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    let mut stack = vec![value];
    while let Some(current) = stack.pop() {
        match current {
            Value::Object(map) => {
                if let Some(found) = map.get(key) {
                    return Some(found);
                }
                stack.extend(map.values());
            }
            Value::Array(items) => stack.extend(items),
            _ => {}
        }
    }
    None
}

/// The replay start token of a chat renderer: a replay continuation, or —
/// the form of the innertube `next` answer — the `reloadContinuationData`
/// token of a renderer marked `isReplay`.
fn replay_token(renderer: &Value) -> Option<String> {
    if let (_, Some(continuation)) = parse_actions(renderer)
        && continuation.kind == ContinuationKind::Replay
    {
        return Some(continuation.token);
    }
    if renderer.get("isReplay").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    renderer
        .get("continuations")?
        .as_array()?
        .iter()
        .find_map(|entry| entry.pointer("/reloadContinuationData/continuation"))
        .and_then(Value::as_str)
        .filter(|token| !token.is_empty())
        .map(str::to_owned)
}

/// Turns the page's own human-readable messages into the precise error;
/// `fallback` applies when the page explains nothing we recognise.
fn classify(renderer: &Value, fallback: YoutubeChatError) -> YoutubeChatError {
    let mut text = String::new();
    collect_text(renderer, &mut text);
    let text = text.to_lowercase();
    if text.contains("turned off") || text.contains("disabled") || text.contains("unavailable") {
        return YoutubeChatError::ChatDisabled;
    }
    if text.contains("member") {
        return YoutubeChatError::MembersOnly;
    }
    fallback
}

/// Appends every `simpleText` / run `text` string found below `value`.
fn collect_text(value: &Value, out: &mut String) {
    if out.len() >= CLASSIFY_TEXT_BUDGET {
        return;
    }
    match value {
        Value::Object(map) => {
            for (key, inner) in map {
                match key.as_str() {
                    "simpleText" | "text" => {
                        if let Some(text) = inner.as_str() {
                            out.push_str(text);
                            out.push(' ');
                        }
                    }
                    _ => collect_text(inner, out),
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_text(item, out);
            }
        }
        _ => {}
    }
}

/// Collects the `videoId` of every `videoRenderer` in a search response.
#[cfg(test)]
fn collect_video_ids(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            if let Some(video) = map.get("videoRenderer")
                && let Some(id) = video.get("videoId").and_then(Value::as_str)
                && !id.is_empty()
            {
                out.push(id.to_owned());
            }
            for inner in map.values() {
                collect_video_ids(inner, out);
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_video_ids(item, out);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use model::chat::ChatEvent;
    use serde_json::json;
    use std::time::Duration;

    /// How long a joined network chat may stay silent before the test fails.
    const NET_EVENT_TIMEOUT: Duration = Duration::from_secs(45);

    #[test]
    fn only_canonical_video_ids_pass_validation() {
        assert!(validate_video_id("dQw4w9WgXcQ").is_ok());
        assert!(validate_video_id("a-_9Z8Y7x6W").is_ok());
        assert_eq!(validate_video_id(""), Err(YoutubeChatError::InvalidVideoId));
        assert_eq!(
            validate_video_id("short"),
            Err(YoutubeChatError::InvalidVideoId)
        );
        assert_eq!(
            validate_video_id("dQw4w9WgXcQx"),
            Err(YoutubeChatError::InvalidVideoId)
        );
        assert_eq!(
            validate_video_id("dQw4w9WgX/"),
            Err(YoutubeChatError::InvalidVideoId)
        );
    }

    #[test]
    fn renderer_is_found_at_any_depth() {
        let page = json!({ "a": { "b": [ { "liveChatRenderer": { "continuations": [] } } ] } });
        assert!(find_renderer(&page, "liveChatRenderer").is_some());
        assert!(find_renderer(&json!({ "x": 1 }), "liveChatRenderer").is_none());
    }

    #[test]
    fn classifier_maps_page_messages() {
        let turned_off = json!({ "messageRenderer": { "simpleText": "Live chat has been turned off for this video." } });
        let members = json!({ "messageRenderer": { "simpleText": "Join this channel to get access to members-only chat." } });
        let opaque = json!({ "simpleText": "Something went wrong" });
        assert_eq!(
            classify(&turned_off, YoutubeChatError::NotLive),
            YoutubeChatError::ChatDisabled
        );
        assert_eq!(
            classify(&members, YoutubeChatError::NotLive),
            YoutubeChatError::MembersOnly
        );
        assert_eq!(
            classify(&opaque, YoutubeChatError::NotLive),
            YoutubeChatError::NotLive
        );
    }

    #[test]
    fn video_ids_are_collected_from_search_results() {
        let response = json!({ "contents": { "sectionListRenderer": { "contents": [
            { "itemSectionRenderer": { "contents": [
                { "videoRenderer": { "videoId": "AAAAAAAAAAA" } },
                { "videoRenderer": { "videoId": "" } },
                { "channelRenderer": { "videoId": "BBBBBBBBBBB" } },
                { "videoRenderer": { "videoId": "CCCCCCCCCCC" } },
            ]}}
        ]}}});
        let mut ids = Vec::new();
        collect_video_ids(&response, &mut ids);
        assert_eq!(ids, vec!["AAAAAAAAAAA", "CCCCCCCCCCC"]);
    }

    #[tokio::test]
    #[ignore = "requires network access to YouTube"]
    async fn net_youtube_chat_live_join() {
        let client = YoutubeChatClient::new().expect("client builds");
        let ids = match client.search_video_ids("lofi", LIVE_SEARCH_PARAMS).await {
            Ok(ids) if !ids.is_empty() => ids,
            other => {
                println!("skipping: no live videos found right now ({other:?})");
                return;
            }
        };
        let mut chat = None;
        for id in ids.iter().take(3) {
            match client.open(id).await {
                Ok(opened) => {
                    chat = Some(opened);
                    break;
                }
                Err(err) => println!("video {id} has no openable live chat: {err}"),
            }
        }
        let Some(mut chat) = chat else {
            println!("skipping: none of the live search hits joined");
            return;
        };
        let first = tokio::time::timeout(NET_EVENT_TIMEOUT, chat.next_event()).await;
        assert_eq!(
            first,
            Ok(Some(ChatEvent::Connected)),
            "joining a live chat starts with Connected"
        );
        let second = tokio::time::timeout(NET_EVENT_TIMEOUT, chat.next_event()).await;
        chat.close();
        match second {
            Ok(Some(ChatEvent::Disconnected { reason })) => {
                println!("the stream ended during the test: {reason}");
            }
            Ok(Some(_)) => {}
            other => panic!("a joined live chat should deliver content, got {other:?}"),
        }
    }

    #[test]
    fn replay_tokens_come_from_replay_renderers_only() {
        let replay = serde_json::json!({ "isReplay": true, "continuations": [
            { "reloadContinuationData": { "continuation": "start-tok" } } ] });
        assert_eq!(replay_token(&replay).as_deref(), Some("start-tok"));
        let live = serde_json::json!({ "continuations": [
            { "reloadContinuationData": { "continuation": "live-tok" } } ] });
        assert_eq!(replay_token(&live), None, "a live chat is not a replay");
        let watch_page = serde_json::json!({ "continuations": [
            { "liveChatReplayContinuationData": { "continuation": "old-tok" } } ] });
        assert_eq!(replay_token(&watch_page).as_deref(), Some("old-tok"));
        assert_eq!(replay_token(&serde_json::json!({})), None);
    }

    #[tokio::test]
    #[ignore = "requires network access to YouTube"]
    async fn net_youtube_chat_replay_pages_seek_and_continue() {
        let client = YoutubeChatClient::new().expect("client builds");
        let ids = match client
            .search_video_ids("live stream", REPLAY_SEARCH_PARAMS)
            .await
        {
            Ok(ids) if !ids.is_empty() => ids,
            other => {
                println!("skipping: search returned nothing ({other:?})");
                return;
            }
        };
        let mut start = None;
        for id in ids.iter().take(12) {
            match client.replay_start(id).await {
                Ok(found) => {
                    start = Some(found);
                    break;
                }
                Err(err) => println!("video {id} has no replay: {err}"),
            }
        }
        let Some(start) = start else {
            println!("skipping: no recent video had a chat replay");
            return;
        };
        let first = client
            .replay_page(&start, ReplayAt::Offset(0))
            .await
            .expect("the first page");
        assert!(!first.items.is_empty(), "the replay has messages");
        let later = client
            .replay_page(&start, ReplayAt::Offset(300_000))
            .await
            .expect("a page five minutes in");
        // Pages are windows that may start before the asked offset; one
        // read at five minutes reaches at least that far (when the chat
        // goes on that long).
        let chat_reaches = first.items.last().map_or(0, |(offset, _)| *offset) >= 300_000
            || later.items.last().map_or(0, |(offset, _)| *offset) >= 300_000;
        if chat_reaches {
            assert!(
                later.items.iter().any(|(offset, _)| *offset >= 300_000),
                "the seek page covers five minutes"
            );
        }
        let cursor = first.next.expect("a next page");
        let next = client
            .replay_page(&start, ReplayAt::Cursor(&cursor))
            .await
            .expect("the next page");
        let last_first = first.items.last().map_or(0, |(offset, _)| *offset);
        if let Some((offset, _)) = next.items.last() {
            assert!(*offset >= last_first, "the cursor continues forward");
        }
    }

    #[tokio::test]
    #[ignore = "requires network access to YouTube"]
    async fn net_youtube_chat_replay() {
        let client = YoutubeChatClient::new().expect("client builds");
        let ids = match client.search_video_ids("news", REPLAY_SEARCH_PARAMS).await {
            Ok(ids) if !ids.is_empty() => ids,
            other => {
                println!("skipping: search returned nothing ({other:?})");
                return;
            }
        };
        let mut chat = None;
        for id in ids.iter().take(5) {
            match client.open_replay(id).await {
                Ok(opened) => {
                    chat = Some(opened);
                    break;
                }
                Err(err) => println!("video {id} has no openable replay: {err}"),
            }
        }
        let Some(mut chat) = chat else {
            println!("skipping: no recent video had an openable chat replay");
            return;
        };
        let first = tokio::time::timeout(NET_EVENT_TIMEOUT, chat.next_event()).await;
        assert_eq!(
            first,
            Ok(Some(ChatEvent::Connected)),
            "opening a replay starts with Connected"
        );
        let second = tokio::time::timeout(NET_EVENT_TIMEOUT, chat.next_event()).await;
        chat.close();
        assert!(
            matches!(second, Ok(Some(_))),
            "a replay delivers messages, got {second:?}"
        );
    }
}
