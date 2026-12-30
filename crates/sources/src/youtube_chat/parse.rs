//! Pure conversion of innertube live chat JSON into [`model::chat`] events.
//!
//! [`parse_actions`] is the whole wire knowledge: it takes one
//! `get_live_chat` / `get_live_chat_replay` response (or a watch-page
//! `liveChatRenderer`, which carries the same `actions` array) and returns
//! the events plus the continuation to poll next. Nothing here touches the
//! network, and nothing here panics on unexpected JSON: unknown renderers
//! simply produce no event.

use std::time::Duration;

use serde_json::Value;
use url::Url;

use model::chat::{
    ChatBadge, ChatClearance, ChatEmote, ChatEvent, ChatMessage, ChatNotice, ChatNoticeKind,
};

/// Lower clamp for the delay between polls.
pub const MIN_POLL_MS: u64 = 500;

/// Upper clamp for the delay between polls.
pub const MAX_POLL_MS: u64 = 10_000;

/// Delay used when a continuation carries no timeout hint at all.
const DEFAULT_POLL_MS: u64 = 4_000;

/// Events extracted per poll at most; newer items in a huge batch are
/// dropped (the next poll starts from the new continuation anyway).
pub const MAX_ACTIONS_PER_POLL: usize = 100;

/// Chat ends: the `Disconnected` reason we send when YouTube stops
/// handing us continuations.
pub(crate) const STREAM_ENDED_REASON: &str = "stream ended";

/// Hosts an emote image URL may come from; anything else is dropped so a
/// malicious or unexpected renderer cannot make viewers load arbitrary
/// images.
const ALLOWED_EMOTE_HOSTS: [&str; 4] = [
    "fonts.gstatic.com",
    "www.gstatic.com",
    "i.ytimg.com",
    "yt3.ggpht.com",
];

/// Which poll endpoint a continuation token belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContinuationKind {
    /// `live_chat/get_live_chat` (a currently live chat).
    Live,
    /// `live_chat/get_live_chat_replay` (a finished stream's replay).
    Replay,
}

/// The next continuation token, the delay YouTube asks us to wait, and the
/// endpoint the token belongs to. `timeout_ms` is already clamped into
/// [`MIN_POLL_MS`]..=[`MAX_POLL_MS`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Continuation {
    /// Opaque innertube continuation token.
    pub token: String,
    /// Delay to wait before polling with this token, in milliseconds.
    pub timeout_ms: u64,
    /// Whether the token is for the live or the replay endpoint.
    pub kind: ContinuationKind,
}

impl Continuation {
    fn new(token: String, timeout_ms: u64, kind: ContinuationKind) -> Self {
        Self {
            token,
            timeout_ms: timeout_ms.clamp(MIN_POLL_MS, MAX_POLL_MS),
            kind,
        }
    }

    /// The clamped poll delay as a duration.
    pub fn timeout(&self) -> Duration {
        Duration::from_millis(self.timeout_ms)
    }
}

/// Parse one `get_live_chat`/`get_live_chat_replay` response (or a raw
/// `liveChatRenderer` seed) into events and the next continuation.
///
/// The response JSON is trusted nowhere: missing or oddly shaped fields
/// yield empty events or no continuation, never a panic.
pub fn parse_actions(response: &Value) -> (Vec<ChatEvent>, Option<Continuation>) {
    let (timed, next) = parse_timed(response);
    (timed.into_iter().map(|(_, event)| event).collect(), next)
}

/// [`parse_actions`] for a chat replay page: every event with its offset
/// into the video in milliseconds (`videoOffsetTimeMsec` of its replay
/// envelope); events without an offset are dropped.
pub fn parse_replay_actions(response: &Value) -> (Vec<(u64, ChatEvent)>, Option<Continuation>) {
    let (timed, next) = parse_timed(response);
    let events = timed
        .into_iter()
        .filter_map(|(offset, event)| offset.map(|offset| (offset, event)))
        .collect();
    (events, next)
}

/// The events of a response with their replay offsets (`None` outside a
/// replay envelope), and the next continuation.
fn parse_timed(response: &Value) -> (Vec<(Option<u64>, ChatEvent)>, Option<Continuation>) {
    let Some(container) = chat_container(response) else {
        return (Vec::new(), None);
    };
    let mut events = Vec::new();
    let mut budget = MAX_ACTIONS_PER_POLL;
    if let Some(actions) = container.get("actions").and_then(Value::as_array) {
        for action in actions {
            // Replay pages wrap each item in a timed envelope.
            let envelope = action.get("replayChatItemAction");
            let offset = envelope
                .and_then(|wrap| wrap.get("videoOffsetTimeMsec"))
                .and_then(|value| match value {
                    Value::String(text) => text.parse::<u64>().ok(),
                    other => other.as_u64(),
                });
            let inner = envelope
                .and_then(|wrap| wrap.get("actions"))
                .and_then(Value::as_array);
            let batch: &[Value] = match inner {
                Some(items) => items.as_slice(),
                None => std::slice::from_ref(action),
            };
            for item in batch {
                if budget == 0 {
                    break;
                }
                budget -= 1;
                if let Some(event) = action_event(item) {
                    events.push((offset, event));
                }
            }
            if budget == 0 {
                break;
            }
        }
    }
    (events, find_continuation(container))
}

/// The seek token of a chat replay page (`playerSeekContinuationData`): with
/// a `playerOffsetMs` it reads the replay from any point of the video.
pub fn replay_seek_token(response: &Value) -> Option<String> {
    chat_container(response)?
        .get("continuations")?
        .as_array()?
        .iter()
        .find_map(|entry| entry.pointer("/playerSeekContinuationData/continuation"))
        .and_then(Value::as_str)
        .filter(|token| !token.is_empty())
        .map(str::to_owned)
}

/// The object holding `actions` and `continuations`: the poll responses
/// nest it at `continuationContents.liveChatContinuation` (older clients
/// used `continuation.liveChatContinuation`); the seed renderer *is* it.
fn chat_container(response: &Value) -> Option<&Value> {
    if response.get("liveChatContinuation").is_some() {
        return response.get("liveChatContinuation");
    }
    for path in ["/continuationContents", "/continuation"] {
        if let Some(cc) = response.pointer(path)
            && let Some(lcc) = cc.get("liveChatContinuation")
        {
            return Some(lcc);
        }
    }
    if response.get("actions").is_some() || response.get("continuations").is_some() {
        return Some(response);
    }
    None
}

/// Pick the next poll continuation. `playerSeekContinuationData` is for
/// seeking and is deliberately ignored: sequential reading follows
/// `invalidationContinuationData` (live) or
/// `liveChatReplayContinuationData` (replay).
fn find_continuation(container: &Value) -> Option<Continuation> {
    let entries = container.get("continuations")?.as_array()?;
    for entry in entries {
        if let Some(data) = entry.get("invalidationContinuationData") {
            let token = cont_token(data)?;
            let timeout = data["timeoutMs"].as_u64().unwrap_or(DEFAULT_POLL_MS);
            return Some(Continuation::new(token, timeout, ContinuationKind::Live));
        }
        if let Some(data) = entry.get("liveChatReplayContinuationData") {
            let token = cont_token(data)?;
            let timeout = data["timeUntilLastMessageMsec"]
                .as_u64()
                .unwrap_or(DEFAULT_POLL_MS);
            return Some(Continuation::new(token, timeout, ContinuationKind::Replay));
        }
    }
    None
}

fn cont_token(data: &Value) -> Option<String> {
    data.get("continuation")?
        .as_str()
        .filter(|token| !token.is_empty())
        .map(str::to_owned)
}

/// One wire action (already unwrapped from any replay envelope) to an
/// event, if we represent it at all.
fn action_event(action: &Value) -> Option<ChatEvent> {
    if let Some(item) = action.pointer("/addChatItemAction/item") {
        return item_event(item);
    }
    if let Some(item_id) = action
        .get("removeChatItemAction")
        .and_then(|rm| rm.get("itemId"))
        .and_then(Value::as_str)
    {
        return Some(ChatEvent::ClearMsg(ChatClearance {
            login: None,
            message_id: Some(item_id.to_owned()),
            duration_secs: None,
        }));
    }
    if let Some(channel_id) = action
        .get("markChatItemsByAuthorAsDeletedAction")
        .and_then(|mark| mark.get("channelId"))
        .and_then(Value::as_str)
    {
        // YouTube identifies the author by external channel id only.
        return Some(ChatEvent::ClearChat(ChatClearance {
            login: Some(channel_id.to_owned()),
            message_id: None,
            duration_secs: None,
        }));
    }
    None
}

/// A chat item renderer to an event. Tickers (paid/sponsor) are skipped on
/// purpose: they mirror the paid message / membership items that arrive as
/// their own `addChatItemAction`, and viewer-engagement notices are
/// channel promos, not chat.
fn item_event(item: &Value) -> Option<ChatEvent> {
    // A renderer that is not an object (junk on the wire) falls through.
    if let Some(renderer) = item
        .get("liveChatTextMessageRenderer")
        .filter(|renderer| renderer.is_object())
    {
        return Some(ChatEvent::Message(text_message(renderer)));
    }
    if let Some(renderer) = item
        .get("liveChatPaidMessageRenderer")
        .filter(|renderer| renderer.is_object())
    {
        return Some(ChatEvent::Notice(paid_notice(renderer)));
    }
    if let Some(renderer) = item
        .get("liveChatMembershipItemRenderer")
        .filter(|renderer| renderer.is_object())
    {
        return Some(ChatEvent::Notice(membership_notice(renderer)));
    }
    if let Some(renderer) = item
        .get("liveChatSponsorshipsGiftPurchaseAnnouncementRenderer")
        .and_then(|gift| gift.get("headerText"))
    {
        return Some(ChatEvent::Notice(ChatNotice {
            kind: ChatNoticeKind::SubGift,
            text: runs_text(renderer.get("runs").and_then(Value::as_array)),
            user: None,
        }));
    }
    if item
        .get("liveChatSponsorshipsGiftRedemptionAnnouncementRenderer")
        .is_some()
        || item.get("liveChatTickerPaidMessageItemRenderer").is_some()
        || item.get("liveChatTickerSponsorItemRenderer").is_some()
        || item
            .get("liveChatViewerEngagementMessageRenderer")
            .is_some()
        || item.get("liveChatPlaceholderItemRenderer").is_some()
    {
        return None;
    }
    None
}

/// A `liveChatTextMessageRenderer` into a [`ChatMessage`].
fn text_message(renderer: &Value) -> ChatMessage {
    let (text, emotes) = message_runs(renderer.pointer("/message/runs").and_then(Value::as_array));
    let display_name = author_display_name(renderer);
    ChatMessage {
        id: str_field(renderer, "id"),
        ts_ms: timestamp_ms(renderer),
        user_id: str_field(renderer, "authorExternalChannelId"),
        login: author_login(&display_name),
        display_name,
        color: None,
        badges: author_badges(renderer),
        text,
        emotes,
        reply_to: None,
        is_action: false,
    }
}

/// A `liveChatPaidMessageRenderer` (Super Chat) into a notice that carries
/// the amount and, when the buyer wrote one, the message text.
fn paid_notice(renderer: &Value) -> ChatNotice {
    let amount = simple_or_runs(renderer.get("purchaseAmountText"));
    let body = message_runs(renderer.pointer("/message/runs").and_then(Value::as_array)).0;
    let text = match (amount.is_empty(), body.is_empty()) {
        (false, false) => format!("{amount}: {body}"),
        (false, true) => amount,
        (true, false) => body,
        (true, true) => String::from("paid message"),
    };
    ChatNotice {
        kind: ChatNoticeKind::Other,
        text,
        user: Some(author_login(&author_display_name(renderer))),
    }
}

/// A `liveChatMembershipItemRenderer` into a `Sub` notice.
fn membership_notice(renderer: &Value) -> ChatNotice {
    let mut text = simple_or_runs(renderer.get("headerText"));
    if text.is_empty() {
        text = simple_or_runs(renderer.get("headerSubtext"));
    }
    if text.is_empty() {
        text = String::from("joined as a member");
    }
    ChatNotice {
        kind: ChatNoticeKind::Sub,
        text,
        user: Some(author_login(&author_display_name(renderer))),
    }
}

/// Flatten `runs` into plain text plus emote ranges. Standard Unicode emoji
/// keep their glyph; custom emoji get their first `:shortcut:` (or their
/// id) as placeholder text. Emoji images become [`ChatEmote::url`] when
/// their host is on the allowlist.
fn message_runs(runs: Option<&Vec<Value>>) -> (String, Vec<ChatEmote>) {
    let mut text = String::new();
    let mut emotes = Vec::new();
    let Some(runs) = runs else {
        return (text, emotes);
    };
    for run in runs {
        if let Some(piece) = run.get("text").and_then(Value::as_str) {
            text.push_str(piece);
            continue;
        }
        let Some(emoji) = run.get("emoji") else {
            continue;
        };
        let id = emoji.get("emojiId").and_then(Value::as_str).unwrap_or("");
        let custom = emoji
            .get("isCustomEmoji")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if !custom && !id.is_empty() && !id.is_ascii() {
            // A standard emoji: its id is the glyph itself, which every
            // browser draws without an image.
            text.push_str(id);
            continue;
        }
        let placeholder = emoji
            .get("shortcuts")
            .and_then(Value::as_array)
            .and_then(|shortcuts| shortcuts.first())
            .and_then(Value::as_str)
            .filter(|shortcut| !shortcut.is_empty())
            .unwrap_or(id);
        if placeholder.is_empty() {
            continue;
        }
        let start = text.chars().count() as u32;
        let end = start + placeholder.chars().count() as u32 - 1;
        text.push_str(placeholder);
        emotes.push(ChatEmote {
            id: id.to_owned(),
            start,
            end,
            url: emote_url(emoji),
        });
    }
    (text, emotes)
}

/// The first thumbnail URL of an emoji whose host is allowlisted. The host
/// is compared whole: a prefix match would let `i.ytimg.com.example` or
/// `i.ytimg.com@example` through.
fn emote_url(emoji: &Value) -> Option<String> {
    let mut thumbnails = emoji
        .pointer("/image/thumbnails")?
        .as_array()?
        .iter()
        .filter_map(|thumb| thumb.get("url").and_then(Value::as_str));
    thumbnails
        .find(|raw| {
            Url::parse(raw).is_ok_and(|url| {
                url.scheme() == "https"
                    && url
                        .host_str()
                        .is_some_and(|host| ALLOWED_EMOTE_HOSTS.contains(&host))
            })
        })
        .map(str::to_owned)
}

/// Author display name from `authorName` (simpleText or runs).
fn author_display_name(item: &Value) -> String {
    simple_or_runs(item.get("authorName"))
}

/// Twitch-style lowercase login from a YouTube display name: drop the
/// leading `@` YouTube names carry, lowercase.
fn author_login(display_name: &str) -> String {
    display_name
        .trim_start_matches('@')
        .to_lowercase()
        .trim()
        .to_owned()
}

/// `authorBadges` to badge names: the known innertube icon types plus
/// custom (membership) badges. `version` is `"1"` because YouTube badges
/// have no public versioned sets like Twitch.
fn author_badges(item: &Value) -> Vec<ChatBadge> {
    let mut badges = Vec::new();
    let Some(entries) = item.get("authorBadges").and_then(Value::as_array) else {
        return badges;
    };
    for entry in entries {
        let Some(badge) = entry.get("liveChatAuthorBadgeRenderer") else {
            continue;
        };
        let icon_type = badge
            .pointer("/icon/iconType")
            .and_then(Value::as_str)
            .unwrap_or("");
        let name = match icon_type {
            "OWNER" => "owner",
            "MODERATOR" => "moderator",
            "MEMBER" => "member",
            "VERIFIED" => "verified",
            "CUSTOM" => "member",
            other => {
                if other.is_empty() {
                    // A badge with a customThumbnail but no icon is the
                    // channel-membership badge.
                    if badge.get("customThumbnail").is_some() {
                        badges.push(ChatBadge {
                            name: "member".to_owned(),
                            version: "1".to_owned(),
                        });
                    }
                    continue;
                }
                badges.push(ChatBadge {
                    name: other.to_lowercase(),
                    version: "1".to_owned(),
                });
                continue;
            }
        };
        badges.push(ChatBadge {
            name: name.to_owned(),
            version: "1".to_owned(),
        });
    }
    badges
}

/// `timestampUsec` (microseconds, as a string) to epoch milliseconds.
fn timestamp_ms(item: &Value) -> u64 {
    item.get("timestampUsec")
        .and_then(Value::as_str)
        .or_else(|| {
            item.get("timestampUsec")
                .and_then(Value::as_u64)
                .map(|_| "")
        })
        .and_then(|raw| raw.parse::<u64>().ok())
        .or_else(|| item.get("timestampUsec").and_then(Value::as_u64))
        .map(|usec| usec / 1_000)
        .unwrap_or(0)
}

fn str_field(item: &Value, key: &str) -> String {
    item.get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned()
}

/// A `{simpleText}` / `{runs}` JSON value as a string.
fn simple_or_runs(value: Option<&Value>) -> String {
    let Some(value) = value else {
        return String::new();
    };
    if let Some(simple) = value.get("simpleText").and_then(Value::as_str) {
        return simple.to_owned();
    }
    if let Some(runs) = value.get("runs").and_then(Value::as_array) {
        return runs_text(Some(runs));
    }
    String::new()
}

/// Runs to text without collecting emotes (used for notices).
fn runs_text(runs: Option<&Vec<Value>>) -> String {
    message_runs(runs).0
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A live `get_live_chat` response carrying one text message with a
    /// standard emoji, one custom emoji run, badges, and a continuation.
    fn one_message_response() -> Value {
        json!({
            "responseContext": {},
            "continuationContents": { "liveChatContinuation": {
                "actions": [{ "addChatItemAction": { "item": {
                    "liveChatTextMessageRenderer": {
                        "id": "CkA...",
                        "timestampUsec": "1795927895516900",
                        "authorName": { "simpleText": "@VelvetCatLounge" },
                        "authorExternalChannelId": "UC9O0HEft...Ow",
                        "authorBadges": [
                            { "liveChatAuthorBadgeRenderer": {
                                "icon": { "iconType": "OWNER" }, "tooltip": "Owner" } },
                            { "liveChatAuthorBadgeRenderer": {
                                "customThumbnail": { "thumbnails": [
                                    { "url": "https://yt3.ggpht.com/badge" } ] },
                                "tooltip": "Membership badge" } }
                        ],
                        "message": { "runs": [
                            { "text": "hello " },
                            { "emoji": {
                                "emojiId": "🎶",
                                "shortcuts": [":musical_notes:"],
                                "image": { "thumbnails": [ {
                                    "url": "https://fonts.gstatic.com/s/e/notoemoji/15.1/1f3b6/72.png"
                                } ] } } },
                            { "emoji": {
                                "emojiId": "QCt8Zabc",
                                "shortcuts": [":partyparrot:"],
                                "image": { "thumbnails": [ {
                                    "url": "https://evil.example.com/x.png"
                                } ] } } },
                            { "text": " world" }
                        ] }
                    }
                } } } ],
                "continuations": [ { "invalidationContinuationData": {
                    "continuation": "tok-next", "timeoutMs": 10000 } } ]
            } }
        })
    }

    #[test]
    fn parses_text_message_with_emoji_badges_and_continuation() {
        let (events, continuation) = parse_actions(&one_message_response());
        assert_eq!(events.len(), 1, "one message expected");
        let ChatEvent::Message(message) = &events[0] else {
            panic!("expected a Message, got {:?}", events[0]);
        };
        assert_eq!(message.id, "CkA...");
        assert_eq!(message.ts_ms, 1795927895516);
        assert_eq!(message.display_name, "@VelvetCatLounge");
        assert_eq!(message.login, "velvetcatlounge");
        assert_eq!(message.user_id, "UC9O0HEft...Ow");
        assert_eq!(message.color, None);
        assert_eq!(message.badges.len(), 2);
        assert_eq!(message.badges[0].name, "owner");
        assert_eq!(message.badges[1].name, "member");
        // The standard emoji keeps its glyph as text (no image needed).
        assert_eq!(message.text, "hello 🎶:partyparrot: world");
        assert_eq!(message.emotes.len(), 1);
        // ":partyparrot:" is 13 characters after "hello 🎶" (7): 7..=19.
        assert_eq!(message.emotes[0].start, 7);
        assert_eq!(message.emotes[0].end, 19);
        assert_eq!(message.emotes[0].id, "QCt8Zabc");
        // The evil.example.com image must never reach viewers.
        assert_eq!(message.emotes[0].url, None);
        let continuation = continuation.expect("continuation expected");
        assert_eq!(continuation.token, "tok-next");
        assert_eq!(continuation.timeout_ms, 10_000);
        assert_eq!(continuation.kind, ContinuationKind::Live);
    }

    #[test]
    fn emote_hosts_must_match_whole() {
        let emoji = |url: &str| json!({ "image": { "thumbnails": [ { "url": url } ] } });
        for bad in [
            "https://i.ytimg.com.example.com/x.png",
            "https://i.ytimg.com@example.com/x.png",
            "http://i.ytimg.com/x.png",
        ] {
            assert_eq!(emote_url(&emoji(bad)), None, "{bad} is refused");
        }
        let good = "https://yt3.ggpht.com/emoji=w48";
        assert_eq!(
            emote_url(&emoji(good)).as_deref(),
            Some(good),
            "an allowlisted host passes"
        );
    }

    #[test]
    fn custom_emoji_keep_their_allowlisted_image() {
        let response = json!({ "continuationContents": { "liveChatContinuation": {
            "actions": [{ "addChatItemAction": { "item": {
                "liveChatTextMessageRenderer": {
                    "id": "CkB", "timestampUsec": "1795927895516900",
                    "authorName": { "simpleText": "@fan" },
                    "message": { "runs": [
                        { "emoji": {
                            "emojiId": "UCxyz/abc",
                            "shortcuts": [":wave:"],
                            "isCustomEmoji": true,
                            "image": { "thumbnails": [ {
                                "url": "https://yt3.ggpht.com/emoji=w24-h24"
                            } ] } } },
                        { "text": " hi 👋" }
                    ] }
                }
            } } }]
        } } });
        let (events, _) = parse_actions(&response);
        let ChatEvent::Message(message) = &events[0] else {
            panic!("expected a Message, got {:?}", events[0]);
        };
        assert_eq!(message.text, ":wave: hi 👋");
        assert_eq!(message.emotes.len(), 1);
        assert_eq!((message.emotes[0].start, message.emotes[0].end), (0, 5));
        assert_eq!(
            message.emotes[0].url.as_deref(),
            Some("https://yt3.ggpht.com/emoji=w24-h24")
        );
    }

    #[test]
    fn parses_paid_message_and_membership_as_notices() {
        // Trimmed from a captured replay page (liveChatPaidMessageRenderer
        // and liveChatMembershipItemRenderer).
        let response = json!({ "actions": [
            { "addChatItemAction": { "item": { "liveChatPaidMessageRenderer": {
                "id": "ChwKPaid", "timestampUsec": "1773688887363235",
                "authorName": { "simpleText": "@erikacb26" },
                "authorExternalChannelId": "UCx",
                "purchaseAmountText": { "simpleText": "$10.00" },
                "message": { "runs": [ { "text": "nice stream" } ] }
            } } } },
            { "addChatItemAction": { "item": { "liveChatMembershipItemRenderer": {
                "id": "ChwKMem", "timestampUsec": "1773688921903768",
                "authorName": { "simpleText": "@onepiecesuckz" },
                "authorExternalChannelId": "UCy",
                "headerSubtext": { "runs": [
                    { "text": "Welcome to " }, { "text": "Fupa Trupa" }, { "text": "!" } ] },
                "authorBadges": [ { "liveChatAuthorBadgeRenderer": {
                    "customThumbnail": { "thumbnails": [
                        { "url": "https://yt3.ggpht.com/badge" } ] } } } ]
            } } } }
        ] });
        let (events, continuation) = parse_actions(&response);
        assert_eq!(events.len(), 2);
        let ChatEvent::Notice(paid) = &events[0] else {
            panic!("expected a Notice, got {:?}", events[0]);
        };
        assert_eq!(paid.kind, ChatNoticeKind::Other);
        assert_eq!(paid.text, "$10.00: nice stream");
        assert_eq!(paid.user.as_deref(), Some("erikacb26"));
        let ChatEvent::Notice(membership) = &events[1] else {
            panic!("expected a Notice, got {:?}", events[1]);
        };
        assert_eq!(membership.kind, ChatNoticeKind::Sub);
        assert_eq!(membership.text, "Welcome to Fupa Trupa!");
        assert!(continuation.is_none());
    }

    #[test]
    fn parses_deletions() {
        let response = json!({ "actions": [
            { "removeChatItemAction": { "itemId": "CkA-1" } },
            { "markChatItemsByAuthorAsDeletedAction": { "channelId": "UC-spam" } }
        ] });
        let (events, _) = parse_actions(&response);
        assert_eq!(events.len(), 2);
        assert_eq!(
            events[0],
            ChatEvent::ClearMsg(ChatClearance {
                login: None,
                message_id: Some("CkA-1".to_owned()),
                duration_secs: None,
            })
        );
        assert_eq!(
            events[1],
            ChatEvent::ClearChat(ChatClearance {
                login: Some("UC-spam".to_owned()),
                message_id: None,
                duration_secs: None,
            })
        );
    }

    #[test]
    fn unwraps_replay_envelopes_and_uses_replay_continuation() {
        let response = json!({ "continuationContents": { "liveChatContinuation": {
            "actions": [ { "replayChatItemAction": {
                "videoOffsetTimeMsec": "60000",
                "actions": [ { "addChatItemAction": { "item": {
                    "liveChatTextMessageRenderer": {
                        "id": "replay-1", "timestampUsec": "1700000000000000",
                        "authorName": { "simpleText": "@a" },
                        "message": { "runs": [ { "text": "hi" } ] }
                    } } } } ] } } ],
            "continuations": [
                { "playerSeekContinuationData": { "continuation": "seek-tok" } },
                { "liveChatReplayContinuationData": {
                    "continuation": "replay-tok", "timeUntilLastMessageMsec": 5000 } }
            ]
        } } });
        let (events, continuation) = parse_actions(&response);
        assert_eq!(events.len(), 1);
        let continuation = continuation.expect("replay continuation expected");
        assert_eq!(continuation.token, "replay-tok");
        assert_eq!(continuation.timeout_ms, 5_000);
        assert_eq!(continuation.kind, ContinuationKind::Replay);
    }

    #[test]
    fn replay_pages_keep_each_items_offset() {
        let item = |id: &str, text: &str| {
            json!({ "addChatItemAction": { "item": { "liveChatTextMessageRenderer": {
                "id": id, "timestampUsec": "1700000000000000",
                "authorName": { "simpleText": "@a" },
                "message": { "runs": [ { "text": text } ] } } } } })
        };
        let response = json!({ "continuationContents": { "liveChatContinuation": {
            "actions": [
                { "replayChatItemAction": { "videoOffsetTimeMsec": "61500",
                    "actions": [ item("r1", "first") ] } },
                { "replayChatItemAction": { "videoOffsetTimeMsec": 90000,
                    "actions": [ item("r2", "second") ] } },
                item("loose", "no envelope")
            ],
            "continuations": [ { "liveChatReplayContinuationData": {
                "continuation": "next-tok", "timeUntilLastMessageMsec": 5000 } } ]
        } } });
        let (events, continuation) = parse_replay_actions(&response);
        let offsets: Vec<u64> = events.iter().map(|(offset, _)| *offset).collect();
        assert_eq!(
            offsets,
            [61_500, 90_000],
            "an item without an envelope has no offset"
        );
        let ChatEvent::Message(first) = &events[0].1 else {
            panic!("a message")
        };
        assert_eq!(first.text, "first");
        assert_eq!(continuation.expect("next").token, "next-tok");
        assert_eq!(
            parse_actions(&response).0.len(),
            3,
            "the live parser keeps all"
        );
    }

    #[test]
    fn clamps_timeouts_and_defaults() {
        let response = |timeout: Value| {
            json!({ "continuations": [ { "invalidationContinuationData": {
                "continuation": "t", "timeoutMs": timeout } } ] })
        };
        let (_, c) = parse_actions(&response(json!(50_000)));
        assert_eq!(c.expect("live").timeout_ms, MAX_POLL_MS);
        let (_, c) = parse_actions(&response(json!(10)));
        assert_eq!(c.expect("live").timeout_ms, MIN_POLL_MS);
        let (_, c) = parse_actions(&json!({
            "continuations": [ { "invalidationContinuationData": { "continuation": "t" } } ] }));
        assert_eq!(c.expect("live").timeout_ms, DEFAULT_POLL_MS);
    }

    #[test]
    fn empty_malformed_and_ended_inputs_never_panic() {
        let empty = json!({ "continuationContents": { "liveChatContinuation": {
            "actions": [], "continuations": [] } } });
        let (events, continuation) = parse_actions(&empty);
        assert!(events.is_empty());
        assert!(continuation.is_none());

        for junk in [
            json!(null),
            json!("text"),
            json!({}),
            json!({ "continuationContents": { "liveChatContinuation": null } }),
            json!({ "actions": [null, 7, {}, { "addChatItemAction": null },
                       { "addChatItemAction": { "item": { "liveChatTextMessageRenderer": 42 } } }] }),
        ] {
            let (events, continuation) = parse_actions(&junk);
            assert!(events.is_empty(), "junk {junk} yielded {events:?}");
            assert!(
                continuation.is_none(),
                "junk {junk} yielded {continuation:?}"
            );
        }
    }

    #[test]
    fn skipped_renderers_yield_no_events() {
        let response = json!({ "actions": [
            { "addChatItemAction": { "item": { "liveChatTickerPaidMessageItemRenderer": {} } } },
            { "addChatItemAction": { "item": { "liveChatTickerSponsorItemRenderer": {} } } },
            { "addChatItemAction": { "item": { "liveChatViewerEngagementMessageRenderer": {} } } },
            { "addChatItemAction": { "item": { "liveChatPlaceholderItemRenderer": {} } } },
            { "addBannerToLiveChatCommand": { "bannerRenderer": {} } }
        ] });
        let (events, _) = parse_actions(&response);
        assert!(events.is_empty());
    }

    #[test]
    fn caps_actions_per_poll() {
        let actions: Vec<Value> = (0..(MAX_ACTIONS_PER_POLL + 20))
            .map(|i| {
                json!({ "addChatItemAction": { "item": { "liveChatTextMessageRenderer": {
                    "id": format!("id-{i}"), "authorName": { "simpleText": "@a" },
                    "message": { "runs": [ { "text": "x" } ] } } } } })
            })
            .collect();
        let (events, _) = parse_actions(&json!({ "actions": actions }));
        assert_eq!(events.len(), MAX_ACTIONS_PER_POLL);
    }
}
