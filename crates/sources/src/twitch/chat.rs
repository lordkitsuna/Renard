//! Anonymous read-only Twitch chat: an IRC line parser ([`parse_irc_line`])
//! and a WebSocket client ([`connect_chat`]).
//!
//! The client logs in as a `justinfan` guest (no account, no OAuth), joins
//! one channel and parses every incoming line into a [`ChatEvent`]. It
//! answers Twitch's `PING` frames itself and never sends anything else.
//! Reconnecting is the caller's job: when the connection dies the reader
//! emits [`ChatEvent::Disconnected`] and stops.
//!
//! Delivery is a bounded `tokio::sync::mpsc` channel (capacity 256) with
//! **backpressure**: if the consumer stops reading, reads from Twitch
//! stall; once the receiver is dropped the reader stops and closes the
//! socket.

use std::borrow::Cow;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use futures_util::SinkExt;
use futures_util::StreamExt;
use model::chat::{
    ChatBadge, ChatClearance, ChatEmote, ChatEvent, ChatMessage, ChatNotice, ChatNoticeKind,
    ChatRoomState,
};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

use crate::error::SourceError;

/// Host of Twitch's anonymous chat WebSocket endpoint.
const CHAT_HOST: &str = "irc-ws.chat.twitch.tv";
/// Shared password for anonymous `justinfan` logins (public knowledge, as
/// streamlink and other clients use).
const ANON_PASS: &str = "SCHMOOPIIE";
/// Channel-event buffer capacity.
const EVENT_BUFFER: usize = 256;
/// How long [`connect_chat`] waits for the WebSocket handshake.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// A frame must arrive within this idle window or the connection is
/// considered dead (Twitch sends a `PING` roughly every 30-60 s when idle).
const READ_TIMEOUT: Duration = Duration::from_secs(120);

/// A live anonymous chat connection; events are queued until read.
#[derive(Debug)]
pub struct TwitchChat {
    events: mpsc::Receiver<ChatEvent>,
    reader: tokio::task::JoinHandle<()>,
}

impl TwitchChat {
    /// Returns the next event, or `None` once the stream has ended (after
    /// the final [`ChatEvent::Disconnected`]).
    pub async fn next_event(&mut self) -> Option<ChatEvent> {
        self.events.recv().await
    }

    /// Stops the reader and closes the socket immediately.
    pub fn close(self) {
        drop(self);
    }
}

impl Drop for TwitchChat {
    fn drop(&mut self) {
        self.reader.abort();
    }
}

/// Connects anonymously to `login`'s chat room.
///
/// `login` must match `^[a-z0-9_]{1,25}$` (Twitch's own channel-name
/// rule); anything else is rejected without touching the network, so a
/// hostile name can never inject IRC commands. On success the returned
/// [`TwitchChat`] has already sent `CAP REQ`, `PASS`, `NICK` and `JOIN`;
/// the first event of the stream is [`ChatEvent::Connected`] once Twitch
/// welcomes the guest nick (IRC `001`). Twitch acks `JOIN` with `JOIN`,
/// `353`/`366` and `ROOMSTATE` for a real channel, but stays silent for a
/// nonexistent login, so `Connected` is tied to the welcome, not the join.
///
/// Errors: [`SourceError::Unavailable`] on connect timeout or invalid
/// login, [`SourceError::Other`] on transport failures; a connection that
/// dies later surfaces as a `Disconnected` event, not an error.
pub async fn connect_chat(login: &str) -> Result<TwitchChat, SourceError> {
    validate_login(login)?;
    let (events_tx, events_rx) = mpsc::channel::<ChatEvent>(EVENT_BUFFER);
    let url = format!("wss://{CHAT_HOST}:443");
    let connect = tokio::time::timeout(CONNECT_TIMEOUT, connect_async(&url))
        .await
        .map_err(|_| SourceError::Unavailable {
            reason: "twitch chat connect timed out".to_owned(),
        })?
        .map_err(|err| SourceError::Other(format!("twitch chat connect: {err}")))?
        .0;
    let login = login.to_owned();
    let reader = tokio::spawn(async move {
        read_loop(connect, events_tx, login).await;
    });
    Ok(TwitchChat {
        events: events_rx,
        reader,
    })
}

/// Rejects logins that could inject CR/LF or extra IRC tokens.
fn validate_login(login: &str) -> Result<(), SourceError> {
    let ok = (1..=25).contains(&login.chars().count())
        && login
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
    if ok {
        Ok(())
    } else {
        Err(SourceError::Unavailable {
            reason: "invalid twitch channel login".to_owned(),
        })
    }
}

/// Runs the connection until it fails or the receiver is dropped, then
/// emits `Disconnected` (best effort).
async fn read_loop(
    mut stream: WebSocketStream<MaybeTlsStream<TcpStream>>,
    events: mpsc::Sender<ChatEvent>,
    login: String,
) {
    let nick = random_guest_nick();
    // Every IRC line must be CR LF terminated; without it Twitch keeps the
    // commands buffered and never answers.
    let handshake = [
        "CAP REQ :twitch.tv/tags twitch.tv/commands\r\n".to_owned(),
        format!("PASS {ANON_PASS}\r\n"),
        format!("NICK {nick}\r\n"),
        format!("JOIN #{login}\r\n"),
    ];
    for command in handshake {
        if stream.send(Message::Text(command.into())).await.is_err() {
            let _ = events
                .send(ChatEvent::Disconnected {
                    reason: "twitch chat closed the handshake".to_owned(),
                })
                .await;
            return;
        }
    }
    let mut joined = false;
    let reason = 'read: loop {
        let frame = match tokio::time::timeout(READ_TIMEOUT, stream.next()).await {
            Err(_) => {
                break "no data from twitch within the read timeout";
            }
            Ok(None) => {
                break "connection closed by twitch";
            }
            Ok(Some(Err(err))) => {
                let owned = format!("websocket error: {err}");
                let _ = events.send(ChatEvent::Disconnected { reason: owned }).await;
                return;
            }
            Ok(Some(Ok(Message::Text(text)))) => text,
            Ok(Some(Ok(Message::Binary(_)))) => continue,
            Ok(Some(Ok(Message::Ping(_)))) => {
                if stream.send(Message::Pong(Vec::new().into())).await.is_err() {
                    break "twitch chat rejected our pong";
                }
                continue;
            }
            Ok(Some(Ok(Message::Pong(_)))) => continue,
            Ok(Some(Ok(Message::Close(_)))) => {
                break "twitch chat closed the connection";
            }
            Ok(Some(Ok(Message::Frame(_)))) => continue,
        };
        // Twitch batches several IRC lines into one WebSocket frame.
        for line in frame.split('\n') {
            match parse_line(line) {
                Line::Welcome => {
                    if !joined {
                        joined = true;
                        if events.send(ChatEvent::Connected).await.is_err() {
                            return;
                        }
                    }
                }
                Line::Ping => {
                    // An IRC-level PING wants the IRC text reply; a
                    // WebSocket pong frame does not count (tungstenite
                    // already answers WebSocket pings by itself).
                    if stream.send(Message::Text(PONG.into())).await.is_err() {
                        break 'read "twitch chat rejected our pong";
                    }
                }
                Line::Ignored => {}
                Line::Event(event) => {
                    if !joined && let ChatEvent::Notice(notice) = &*event {
                        let reject = format!("twitch chat rejected our join: {}", notice.text);
                        let _ = events
                            .send(ChatEvent::Disconnected { reason: reject })
                            .await;
                        return;
                    }
                    if events.send(*event).await.is_err() {
                        return;
                    }
                }
            }
        }
    };
    let _ = events
        .send(ChatEvent::Disconnected {
            reason: reason.to_owned(),
        })
        .await;
}

/// A 5-digit pseudo-random guest nickname (no entropy requirement).
fn random_guest_nick() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|since| since.subsec_nanos())
        .unwrap_or(42_424_242);
    format!("justinfan{}", nanos % 90_000 + 10_000)
}

/// A parsed transport line: a chat event or protocol control. The event is
/// boxed because `ChatEvent` is much larger than a tag.
enum Line {
    Event(Box<ChatEvent>),
    /// `001` welcome: the server accepted PASS/NICK (registration done).
    Welcome,
    Ping,
    Ignored,
}

/// Wraps a parsed event for the private [`Line`] type.
fn event(value: ChatEvent) -> Line {
    Line::Event(Box::new(value))
}

/// The reply to Twitch's IRC `PING :tmi.twitch.tv`.
const PONG: &str = "PONG :tmi.twitch.tv\r\n";

/// Parses one Twitch IRC line into a [`ChatEvent`].
///
/// Returns `None` for protocol lines (`PING`, `JOIN`, `CAP`, `NAMES`, ...)
/// and for anything unparseable; never panics.
pub fn parse_irc_line(line: &str) -> Option<ChatEvent> {
    match parse_line(line) {
        Line::Event(event) => Some(*event),
        Line::Welcome | Line::Ping | Line::Ignored => None,
    }
}

fn parse_line(line: &str) -> Line {
    let rest = line.trim_end_matches(['\r', '\n']);
    let (rest, tags) = match rest.strip_prefix('@') {
        Some(with_tags) => match with_tags.split_once(' ') {
            Some((tag_str, after)) => (after, parse_tags(tag_str)),
            None => return Line::Ignored,
        },
        None => (rest, Vec::new()),
    };
    let (rest, prefix) = match rest.strip_prefix(':') {
        Some(with_prefix) => match with_prefix.split_once(' ') {
            Some((prefix, after)) => (after, prefix),
            None => return Line::Ignored,
        },
        None => (rest, ""),
    };
    let (command, params) = match rest.split_once(' ') {
        Some((command, params)) => (command, params),
        None => (rest, ""),
    };
    match command {
        "PING" => Line::Ping,
        "001" => Line::Welcome,
        "PRIVMSG" => parse_privmsg(&tags, prefix, params),
        "USERNOTICE" => parse_usernotice(&tags, params),
        "CLEARCHAT" => parse_clearchat(&tags, params),
        "CLEARMSG" => parse_clearmsg(&tags, params),
        "ROOMSTATE" => event(ChatEvent::RoomState(parse_roomstate(&tags))),
        _ => Line::Ignored,
    }
}

/// One IRCv3 tag: the key and its unescaped value, borrowed from the line
/// unless the value had escapes.
type Tag<'a> = (&'a str, Cow<'a, str>);

/// IRCv3 tag map: `key=value;key=value`, values unescaped.
fn parse_tags(raw: &str) -> Vec<Tag<'_>> {
    let mut tags = Vec::new();
    for pair in raw.split(';') {
        if let Some((key, value)) = pair.split_once('=') {
            let value = if value.contains('\\') {
                Cow::Owned(unescape_tag_value(value))
            } else {
                Cow::Borrowed(value)
            };
            tags.push((key, value));
        }
    }
    tags
}

/// Undoes the IRCv3 tag escapes `\s`, `\:`, `\\`, `\r`, `\n`.
fn unescape_tag_value(value: &str) -> String {
    if !value.contains('\\') {
        return value.to_owned();
    }
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.next() {
            Some('s') => out.push(' '),
            Some(':') => out.push(':'),
            Some('\\') => out.push('\\'),
            Some('r') => out.push('\r'),
            Some('n') => out.push('\n'),
            Some('N') => {}
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

fn tag<'a>(tags: &'a [Tag<'_>], key: &str) -> Option<&'a str> {
    tags.iter().find(|(k, _)| *k == key).map(|(_, v)| &**v)
}

/// Splits IRC params into `(channel, middle, trailing)`.
fn split_params(params: &str) -> (Option<&str>, Option<&str>, Option<&str>) {
    let (channel, rest) = match params.split_once(' ') {
        Some(parts) => parts,
        None => (params, ""),
    };
    let (middle, trailing) = match rest.strip_prefix(':') {
        Some(trailing) => (None, Some(trailing)),
        None => match rest.split_once(':') {
            Some((middle, trailing)) => (
                if middle.ends_with(' ') {
                    Some(middle.trim_end())
                } else {
                    Some(middle)
                },
                Some(trailing),
            ),
            None => (if rest.is_empty() { None } else { Some(rest) }, None),
        },
    };
    (
        if channel.is_empty() {
            None
        } else {
            Some(channel)
        },
        middle,
        trailing,
    )
}

fn parse_privmsg(tags: &[Tag<'_>], prefix: &str, params: &str) -> Line {
    let (_channel, _middle, trailing) = split_params(params);
    let raw = match trailing {
        Some(text) => text,
        None => return Line::Ignored,
    };
    // `/me` arrives as the CTCP wrapper `\x01ACTION <text>\x01`.
    let (text, is_action) = match raw.strip_prefix('\u{1}') {
        Some(inner) => {
            let inner = inner.strip_suffix('\u{1}').unwrap_or(inner);
            (inner.strip_prefix("ACTION ").unwrap_or(inner), true)
        }
        None => (raw, false),
    };
    let login = prefix.split('!').next().unwrap_or(prefix);
    let display_name = tag(tags, "display-name").unwrap_or(login).to_owned();
    let emotes = match tag(tags, "emotes") {
        Some(spec) => parse_emotes(spec, text),
        None => Vec::new(),
    };
    event(ChatEvent::Message(ChatMessage {
        id: tag(tags, "id").unwrap_or_default().to_owned(),
        ts_ms: tag(tags, "tmi-sent-ts")
            .and_then(|ts| ts.parse::<u64>().ok())
            .unwrap_or(0),
        user_id: tag(tags, "user-id").unwrap_or_default().to_owned(),
        login: login.to_owned(),
        display_name,
        color: tag(tags, "color").map(str::to_owned),
        badges: parse_badges(tag(tags, "badges")),
        text: text.to_owned(),
        emotes,
        reply_to: tag(tags, "reply-parent-msg-id").map(str::to_owned),
        is_action,
    }))
}

fn parse_badges(raw: Option<&str>) -> Vec<ChatBadge> {
    let Some(raw) = raw.filter(|raw| !raw.is_empty()) else {
        return Vec::new();
    };
    let mut badges = Vec::new();
    for pair in raw.split(',') {
        if let Some((name, version)) = pair.split_once('/') {
            badges.push(ChatBadge {
                name: name.to_owned(),
                version: version.to_owned(),
            });
        }
    }
    badges
}

/// Parses an `emotes` tag (`id:start-end,start/id:...`) into code-point
/// ranges into `text`. For ACTION messages the wire ranges index the text
/// inside the `\x01ACTION ` wrapper, which is `text` itself. Ranges that
/// cannot address `text` are dropped.
fn parse_emotes(spec: &str, text: &str) -> Vec<ChatEmote> {
    let char_count = text.chars().count() as u64;
    let mut emotes = Vec::new();
    for group in spec.split('/') {
        let Some((id, ranges)) = group.split_once(':') else {
            continue;
        };
        for range in ranges.split(',') {
            let (start, end) = match range.split_once('-') {
                Some((start, end)) => (start, end),
                None => (range, range),
            };
            let (Ok(start), Ok(end)) = (start.parse::<u64>(), end.parse::<u64>()) else {
                continue;
            };
            if start > end || end >= char_count {
                continue;
            }
            emotes.push(ChatEmote {
                id: id.to_owned(),
                start: start as u32,
                end: end as u32,
                url: None,
            });
        }
    }
    emotes
}

fn parse_usernotice(tags: &[Tag<'_>], params: &str) -> Line {
    let (_channel, middle, trailing) = split_params(params);
    let kind = match tag(tags, "msg-id") {
        Some("sub") => ChatNoticeKind::Sub,
        Some("resub") => ChatNoticeKind::Resub,
        Some("subgift") => ChatNoticeKind::SubGift,
        Some("raid") => ChatNoticeKind::Raid,
        Some("announcement") => ChatNoticeKind::Announcement,
        _ => ChatNoticeKind::Other,
    };
    let text = match tag(tags, "system-msg") {
        Some(system_msg) if !system_msg.is_empty() => system_msg.to_owned(),
        _ => trailing.unwrap_or_default().to_owned(),
    };
    let user = tag(tags, "display-name")
        .map(str::to_owned)
        .or_else(|| middle.map(str::to_owned))
        .filter(|user| !user.is_empty());
    event(ChatEvent::Notice(ChatNotice { kind, text, user }))
}

fn parse_clearchat(tags: &[Tag<'_>], params: &str) -> Line {
    // The target of CLEARCHAT is the trailing param (`#chan :target`).
    let (_channel, middle, trailing) = split_params(params);
    let Some(target) = middle.or(trailing) else {
        return Line::Ignored;
    };
    // A CLEARCHAT whose target is a message id is a single-message delete.
    if tag(tags, "msg-id") == Some("msg_deleted") {
        return event(ChatEvent::ClearMsg(ChatClearance {
            login: None,
            message_id: Some(target.to_owned()),
            duration_secs: None,
        }));
    }
    event(ChatEvent::ClearChat(ChatClearance {
        login: Some(target.to_owned()),
        message_id: None,
        duration_secs: tag(tags, "duration").and_then(|duration| duration.parse().ok()),
    }))
}

fn parse_clearmsg(tags: &[Tag<'_>], params: &str) -> Line {
    let (_channel, middle, trailing) = split_params(params);
    let target = tag(tags, "target-msg-id")
        .or(middle)
        .or(trailing)
        .unwrap_or_default();
    event(ChatEvent::ClearMsg(ChatClearance {
        login: None,
        message_id: Some(target.to_owned()),
        duration_secs: None,
    }))
}

fn parse_roomstate(tags: &[Tag<'_>]) -> ChatRoomState {
    ChatRoomState {
        slow_seconds: tag(tags, "slow").and_then(|slow| slow.parse().ok()),
        followers_only_minutes: tag(tags, "followers-only")
            .and_then(|minutes| minutes.parse().ok()),
        emote_only: tag(tags, "emote-only").map(|flag| flag == "1"),
        subs_only: tag(tags, "subs-only").map(|flag| flag == "1"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_privmsg_with_full_tags() {
        let line = "@badges=subscriber/6-months,moderator/1;color=#1E90FF;display-name=GoodGuy;\
                    emotes=6692:0-4;id=aaa111-1;tmi-sent-ts=1700000000000;user-id=42069 \
                    :goodguy!goodguy@goodguy.tmi.twitch.tv PRIVMSG #chan :Kappa hello";
        let event = parse_irc_line(line).expect("parses");
        let ChatEvent::Message(message) = event else {
            panic!("expected Message, got {event:?}");
        };
        assert_eq!(message.login, "goodguy", "login from prefix");
        assert_eq!(message.display_name, "GoodGuy");
        assert_eq!(message.id, "aaa111-1");
        assert_eq!(message.ts_ms, 1_700_000_000_000);
        assert_eq!(message.user_id, "42069");
        assert_eq!(message.color.as_deref(), Some("#1E90FF"));
        assert_eq!(message.badges.len(), 2, "two badges");
        assert_eq!(message.badges[0].name, "subscriber");
        assert_eq!(message.badges[0].version, "6-months");
        assert_eq!(message.text, "Kappa hello");
        assert!(!message.is_action);
        assert_eq!(message.emotes.len(), 1, "one emote");
        assert_eq!(message.emotes[0].id, "6692");
        assert_eq!(&message.text.chars().take(5).collect::<String>(), "Kappa");
    }

    #[test]
    fn parses_action_and_shifts_emotes() {
        // A bare `\x01` wrapper without the CTCP word still counts.
        let line = ":user!user@user.tmi.twitch.tv PRIVMSG #chan :\u{1}waves Kappa\u{1}";
        let event = parse_irc_line(line).expect("parses");
        let ChatEvent::Message(message) = event else {
            panic!("expected Message, got {event:?}");
        };
        assert!(message.is_action, "/me is an action");
        assert_eq!(message.text, "waves Kappa");
    }

    #[test]
    fn action_wrapper_word_is_stripped_and_emotes_index_the_text() {
        let line = "@emotes=25:6-10 :user!user@user.tmi.twitch.tv PRIVMSG #chan \
                    :\u{1}ACTION waves Kappa\u{1}";
        let event = parse_irc_line(line).expect("parses");
        let ChatEvent::Message(message) = event else {
            panic!("expected Message, got {event:?}");
        };
        assert!(message.is_action, "/me is an action");
        assert_eq!(message.text, "waves Kappa", "the ACTION word is stripped");
        assert_eq!(message.emotes.len(), 1, "the emote is kept");
        let emote = &message.emotes[0];
        let covered: String = message
            .text
            .chars()
            .skip(emote.start as usize)
            .take((emote.end - emote.start + 1) as usize)
            .collect();
        assert_eq!(covered, "Kappa", "the range addresses the stripped text");
    }

    #[test]
    fn emote_ranges_are_code_points_with_emoji() {
        // "hi 👋 Kappa" — the emote starts at code point 5, byte 8.
        let text = "hi \u{1F44B} Kappa";
        let emotes = parse_emotes("6692:5-9", text);
        assert_eq!(emotes.len(), 1, "one emote kept");
        let slice: String = text.chars().skip(5).take(5).collect();
        assert_eq!(slice, "Kappa", "range addresses chars, not bytes");
        // A byte-based parser would put the emote outside the text:
        let dropped = parse_emotes("6692:8-12", text);
        assert!(
            dropped.is_empty(),
            "out-of-code-point range dropped, no panic"
        );
    }

    #[test]
    fn decodes_tag_escapes() {
        assert_eq!(unescape_tag_value(r"a\sb\c:d\\e\r\nf"), "a b\\c:d\\e\r\nf");
        assert_eq!(unescape_tag_value(r"no escapes"), "no escapes");
        assert_eq!(unescape_tag_value(r"trailing\"), "trailing\\");
    }

    #[test]
    fn parses_usernotice_kinds() {
        let line = "@msg-id=resub;system-msg=cooluser\\sthat\\swas\\sgreat;display-name=cooluser \
                    :tmi.twitch.tv USERNOTICE #chan :thanks";
        let event = parse_irc_line(line).expect("parses");
        let ChatEvent::Notice(notice) = event else {
            panic!("expected Notice, got {event:?}");
        };
        assert_eq!(notice.kind, ChatNoticeKind::Resub);
        assert_eq!(notice.text, "cooluser that was great");
        assert_eq!(notice.user.as_deref(), Some("cooluser"));

        let raid = "@msg-id=raid;display-name=RaidLeader :tmi.twitch.tv USERNOTICE #chan";
        let event = parse_irc_line(raid).expect("parses");
        let ChatEvent::Notice(notice) = event else {
            panic!("expected Notice, got {event:?}");
        };
        assert_eq!(notice.kind, ChatNoticeKind::Raid);
        assert_eq!(notice.text, "", "no system-msg and no trailing");

        let unknown = "@msg-id=somefuturenotice :tmi.twitch.tv USERNOTICE #chan :hello";
        let event = parse_irc_line(unknown).expect("parses");
        let ChatEvent::Notice(notice) = event else {
            panic!("expected Notice, got {event:?}");
        };
        assert_eq!(notice.kind, ChatNoticeKind::Other);
        assert_eq!(notice.text, "hello");
    }

    #[test]
    fn parses_clearchat_ban_timeout_and_delete() {
        let ban = ":tmi.twitch.tv CLEARCHAT #chan :banneduser";
        let event = parse_irc_line(ban).expect("parses");
        let ChatEvent::ClearChat(clear) = event else {
            panic!("expected ClearChat, got {event:?}");
        };
        assert_eq!(clear.login.as_deref(), Some("banneduser"));
        assert_eq!(clear.duration_secs, None, "no duration = permanent");

        let timeout = "@duration=600 :tmi.twitch.tv CLEARCHAT #chan :banneduser";
        let event = parse_irc_line(timeout).expect("parses");
        let ChatEvent::ClearChat(clear) = event else {
            panic!("expected ClearChat, got {event:?}");
        };
        assert_eq!(clear.duration_secs, Some(600));

        let deleted = "@login=sender;msg-id=msg_deleted;target-msg-id=abc-123 \
                       :tmi.twitch.tv CLEARCHAT #chan :abc-123";
        let event = parse_irc_line(deleted).expect("parses");
        let ChatEvent::ClearMsg(clear) = event else {
            panic!("expected ClearMsg, got {event:?}");
        };
        assert_eq!(clear.message_id.as_deref(), Some("abc-123"));
    }

    #[test]
    fn parses_clearmsg_and_roomstate() {
        let line = "@login=sender;target-msg-id=abc-123 :tmi.twitch.tv CLEARMSG #chan :oops";
        let event = parse_irc_line(line).expect("parses");
        let ChatEvent::ClearMsg(clear) = event else {
            panic!("expected ClearMsg, got {event:?}");
        };
        assert_eq!(clear.message_id.as_deref(), Some("abc-123"));

        let line = "@emote-only=1;followers-only=-1;r9k=0;slow=30;subs-only=0 \
                    :tmi.twitch.tv ROOMSTATE #chan";
        let event = parse_irc_line(line).expect("parses");
        let ChatEvent::RoomState(state) = event else {
            panic!("expected RoomState, got {event:?}");
        };
        assert_eq!(state.slow_seconds, Some(30));
        assert_eq!(state.followers_only_minutes, None, "-1 does not parse");
        assert_eq!(state.emote_only, Some(true));
        assert_eq!(state.subs_only, Some(false));

        let bare = parse_irc_line(":tmi.twitch.tv ROOMSTATE #chan").expect("parses");
        let ChatEvent::RoomState(state) = bare else {
            panic!("expected RoomState, got {bare:?}");
        };
        assert_eq!(state, ChatRoomState::default());
    }

    #[test]
    fn control_and_malformed_lines_are_not_events() {
        assert!(matches!(parse_line("PING :tmi.twitch.tv"), Line::Ping));
        assert!(matches!(
            parse_line(":tmi.twitch.tv PING :tmi.twitch.tv"),
            Line::Ping
        ));
        assert!(matches!(
            parse_line(":tmi.twitch.tv 001 justinfan12345 :Welcome, GLHF!"),
            Line::Welcome
        ));
        assert_eq!(parse_irc_line("PING :tmi.twitch.tv"), None);
        assert_eq!(
            parse_irc_line(":tmi.twitch.tv 001 justinfan12345 :Welcome, GLHF!"),
            None
        );
        assert_eq!(parse_irc_line("JOIN #chan"), None);
        assert_eq!(parse_irc_line(""), None);
        assert_eq!(parse_irc_line("@"), None);
        assert_eq!(parse_irc_line("@a=b"), None);
        assert_eq!(parse_irc_line(":nick"), None);
        assert_eq!(parse_irc_line("PRIVMSG"), None);
        assert_eq!(parse_irc_line("PRIVMSG #chan"), None);
        assert_eq!(parse_irc_line("@badges :x PRIVMSG #c"), None);
        // Missing optional tags still parse with defaults.
        let line = ":user!user@user.tmi.twitch.tv PRIVMSG #chan :plain text";
        let event = parse_irc_line(line).expect("parses");
        let ChatEvent::Message(message) = event else {
            panic!("expected Message, got {event:?}");
        };
        assert_eq!(message.id, "");
        assert_eq!(message.ts_ms, 0);
        assert_eq!(message.display_name, "user");
        assert!(message.badges.is_empty());
        assert!(message.emotes.is_empty());
        assert_eq!(message.reply_to, None);
    }

    #[test]
    fn login_validation_blocks_injection() {
        assert!(validate_login("some_channel_9").is_ok());
        assert!(validate_login("a").is_ok());
        for bad in [
            "",
            "UPPER",
            "has space",
            "has-dash",
            "emoji😀",
            "cr\rinject",
            "lf\ninject",
            "way_too_long_channel_name_over_25",
        ] {
            assert!(validate_login(bad).is_err(), "{bad:?} must be rejected");
        }
    }
}
