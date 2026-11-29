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
        let renderer = find_renderer(&page, "liveChatRenderer")
            .cloned()
            .unwrap_or_else(|| page.clone());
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
