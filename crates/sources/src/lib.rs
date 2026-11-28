//! Source-agnostic content items (videos, live streams, VODs and clips).
//!
//! Every `Source` turns service-specific identifiers into the shared types in
//! `model::source` (`Item`, `LiveStatus`, `Playback`), so feeds and the web
//! UI can stay agnostic of whether the content is YouTube or Twitch.
//! Phase 1 ships the trait and the YouTube implementation (wrapping a shared
//! `Extractor`); nothing calls this crate yet.

mod error;
mod source;
mod twitch;
mod youtube;

#[cfg(test)]
mod tests;

pub use error::SourceError;
pub use source::Source;
pub use twitch::TwitchSource;
pub use twitch::assets::{EmoteAsset, EmoteMap, EmoteProvider};
pub use twitch::chat::{TwitchChat, connect_chat, parse_irc_line};
pub use twitch::vod::{MutedSegment, VodItem, VodListPage, VodPlayback};
pub use twitch::vod_chat::{VodChatComment, VodChatPage};
pub use youtube::YouTubeSource;
