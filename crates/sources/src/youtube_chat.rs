//! Anonymous YouTube live chat (and chat replay) reader.
//!
//! Produces the same [`model::chat`] events as the Twitch chat reader so a
//! later step can feed them into the existing chat hub. Read-only: this
//! module never sends. The flow (verified against live endpoints, see
//! `docs/inventory/youtube-chat.md`):
//!
//! - live: the `/live_chat?v=<id>` page carries a `liveChatRenderer` with a
//!   seed batch of actions and an `invalidationContinuationData` token;
//!   repeated `POST youtubei/v1/live_chat/get_live_chat` with that token
//!   return deltas plus the next token and `timeoutMs`;
//! - replay: the `/watch` page token is posted to
//!   `youtubei/v1/live_chat/get_live_chat_replay` with `playerOffsetMs`,
//!   paginating via `liveChatReplayContinuationData`.

mod client;
mod parse;
mod stream;
mod transport;

pub use client::{ReplayAt, ReplayPage, ReplayStart, YoutubeChatClient};
pub use parse::Continuation;
pub use parse::ContinuationKind;
pub use parse::MAX_ACTIONS_PER_POLL;
pub use parse::MAX_POLL_MS;
pub use parse::MIN_POLL_MS;
pub use parse::parse_actions;
pub use parse::parse_replay_actions;
pub use stream::YoutubeChat;

use crate::error::SourceError;

/// Failures of the YouTube live chat reader.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum YoutubeChatError {
    /// The video id is not an 11-character YouTube id.
    #[error("invalid video id")]
    InvalidVideoId,

    /// The video does not exist (or is not visible anonymously).
    #[error("video not found")]
    NotFound,

    /// The video's live chat is turned off.
    #[error("live chat is disabled for this video")]
    ChatDisabled,

    /// The video is not currently live (upcoming, or ended with the caller
    /// asking for live chat; use `open_replay` for a replay).
    #[error("video is not live")]
    NotLive,

    /// No chat replay exists for this video (it never was live, the replay
    /// was turned off, or it is still live).
    #[error("no chat replay for this video")]
    NoReplay,

    /// The chat is restricted to channel members.
    #[error("chat is members-only")]
    MembersOnly,

    /// YouTube is rate limiting this server; retry later.
    #[error("source is throttling the server; try again later")]
    Throttled,

    /// Any other failure (network, HTTP status, unexpected JSON, ...).
    #[error("{0}")]
    Other(String),
}

/// Maps a [`YoutubeChatError`] onto the crate-wide [`SourceError`].
impl From<YoutubeChatError> for SourceError {
    fn from(err: YoutubeChatError) -> Self {
        match err {
            YoutubeChatError::NotFound => SourceError::NotFound,
            YoutubeChatError::Throttled => SourceError::Throttled,
            other => SourceError::Unavailable {
                reason: other.to_string(),
            },
        }
    }
}
