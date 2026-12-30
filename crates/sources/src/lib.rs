//! Source-agnostic content items (videos, live streams, VODs and clips).
//!
//! Every `Source` turns service-specific identifiers into the shared types in
//! `model::source` (`Item`, `LiveStatus`, `Playback`), so feeds and the web
//! UI can stay agnostic of whether the content is YouTube or Twitch.
//! The crate also holds the Twitch side the API uses directly (GQL lookups,
//! VODs, playback, chat, OAuth) and the YouTube live chat reader.

mod error;
mod source;
mod twitch;
mod youtube;
mod youtube_chat;

#[cfg(test)]
mod tests;

pub use error::SourceError;
pub use source::{ChannelMetaSource, Source, VodInfoSource, VodListSource};
pub use twitch::assets::{EmoteAsset, EmoteMap, EmoteProvider};
pub use twitch::chat::{TwitchChat, connect_chat, parse_irc_line};
pub use twitch::oauth::{
    CHAT_SEND_SCOPE, DeviceFlow, DevicePoll, SendReceipt, SendTarget, TokenSet, TokenValidation,
    TwitchOAuthClient, TwitchOAuthError,
};
pub use twitch::search::{TwitchChannelHit, TwitchSearch, TwitchStreamHit};
pub use twitch::vod::{MutedSegment, VodDetails, VodItem, VodListPage, VodPlayback};
pub use twitch::vod_chat::{VodChatComment, VodChatPage};
pub use twitch::{SESSION_REJECTED, TwitchSource};
pub use youtube::YouTubeSource;
pub use youtube_chat::{
    Continuation, ContinuationKind, MAX_ACTIONS_PER_POLL, MAX_POLL_MS, MIN_POLL_MS, ReplayAt,
    ReplayPage, ReplayStart, YoutubeChat, YoutubeChatClient, YoutubeChatError, parse_actions,
    parse_replay_actions,
};
