//! Chat event types shared between the chat sources (Twitch IRC, later
//! YouTube live chat) and the web UI relay.
//!
//! Pure data: the source layer parses service wire formats into these
//! events; the relay forwards them verbatim. All ranges (emotes) are
//! code-point indices into the associated text, inclusive on both ends.

use serde::{Deserialize, Serialize};

/// One thing that happened in a chat room.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ChatEvent {
    /// A message written by a user.
    Message(ChatMessage),
    /// A system notice (subscription, raid, announcement, ...).
    Notice(ChatNotice),
    /// A user was timed out or banned (`login` set), or a message was
    /// removed through a moderation action (`message_id` set).
    ClearChat(ChatClearance),
    /// A single message was removed (deleted by the user or a moderator).
    ClearMsg(ChatClearance),
    /// Room moderation settings changed; only changed flags are `Some`.
    RoomState(ChatRoomState),
    /// The reader is connected and the guest nick was welcomed (`001`).
    Connected,
    /// The connection ended; reconnecting is the caller's job.
    Disconnected {
        /// Human-readable reason (transport error, idle timeout, ...).
        reason: String,
    },
}

/// A chat message written by a user.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessage {
    /// Server-assigned unique message id (empty if the source omitted it).
    pub id: String,
    /// Timestamp in epoch milliseconds (0 if the source omitted it).
    pub ts_ms: u64,
    /// Server-assigned user id (empty if the source omitted it).
    pub user_id: String,
    /// Lowercase login name.
    pub login: String,
    /// Possibly-capitalized, possibly-localized display name.
    pub display_name: String,
    /// Name color as `#rrggbb` if the user has one set.
    pub color: Option<String>,
    /// Badge sets with the version the user is showing.
    pub badges: Vec<ChatBadge>,
    /// Message text (ACTION wrappers stripped; `/me` sets `is_action`).
    pub text: String,
    /// Emotes appearing in `text`, as code-point ranges into it.
    pub emotes: Vec<ChatEmote>,
    /// Message id this replies to, if any.
    pub reply_to: Option<String>,
    /// True for `/me` (ACTION) messages.
    pub is_action: bool,
}

/// A badge: the badge set name and the version being displayed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatBadge {
    /// Badge set name (e.g. `subscriber`).
    pub name: String,
    /// Badge set version (e.g. `6-months`).
    pub version: String,
}

/// An emote occurrence inside a message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatEmote {
    /// Emote id (global emotes are numeric; channel emotes may not be).
    pub id: String,
    /// First code point of the emote in the message text (inclusive).
    pub start: u32,
    /// Last code point of the emote in the message text (inclusive).
    pub end: u32,
    /// Direct image URL when the source carries one (YouTube custom and
    /// standard emoji). `None` for sources whose emote images are resolved
    /// by the viewer through an asset provider (Twitch third-party emotes).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

/// A system notice in the room.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatNotice {
    /// What kind of notice this is.
    pub kind: ChatNoticeKind,
    /// Human-readable system message.
    pub text: String,
    /// User the notice is about, if any.
    pub user: Option<String>,
}

/// The kinds of system notices we distinguish; anything else is `Other`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChatNoticeKind {
    /// A new subscription.
    Sub,
    /// A renewed subscription (with optional cumulative months / streak).
    Resub,
    /// A subscription gifted to someone else.
    SubGift,
    /// A channel raid.
    Raid,
    /// A moderator announcement.
    Announcement,
    /// Any other notice.
    Other,
}

/// A moderation action: a user suspension or a message removal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatClearance {
    /// The user who was timed out or banned, if the action targets a user.
    pub login: Option<String>,
    /// The removed message's id, if the action targets a message.
    pub message_id: Option<String>,
    /// Timeout length in seconds; `None` means a permanent ban.
    pub duration_secs: Option<u64>,
}

/// Room moderation settings; only flags the source reported are `Some`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatRoomState {
    /// Slow mode: minimum seconds between messages (`Some(0)` = off).
    pub slow_seconds: Option<u64>,
    /// Followers-only: minimum follow age in minutes (`Some(0)` = off).
    pub followers_only_minutes: Option<u64>,
    /// Emote-only mode (`Some(false)` = off).
    pub emote_only: Option<bool>,
    /// Subscribers-only mode (`Some(false)` = off).
    pub subs_only: Option<bool>,
}
