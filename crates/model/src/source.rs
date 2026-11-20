//! Source-agnostic item types shared by every `Source` implementation.
//!
//! These types carry one piece of content (video, live stream, VOD or clip)
//! without Piped's wire shape, so a source can be YouTube today and Twitch
//! later behind the same `Source` trait.

use serde::{Deserialize, Serialize};

/// A content service.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Service {
    #[default]
    YouTube,
    Twitch,
}

/// The kind of content an item is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ItemKind {
    /// A regular uploaded video.
    #[default]
    Video,
    /// A live stream.
    Live,
    /// A past live stream (VOD).
    Vod,
    /// A short clip.
    Clip,
}

/// One piece of content from a channel.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Item {
    /// The item's service.
    pub service: Service,
    /// The item's service-specific id (e.g. a YouTube video id).
    pub id: String,
    /// What kind of content this is.
    pub kind: ItemKind,
    /// Display title; `None` when unknown.
    pub title: Option<String>,
    /// The owning channel's service id.
    pub channel_id: String,
    /// The owning channel's display name; `None` when unknown.
    pub channel_name: Option<String>,
    /// Thumbnail URL; `None` when unknown.
    pub thumbnail: Option<String>,
    /// Publish timestamp in milliseconds since epoch; `None` when unknown.
    pub published_ms: Option<i64>,
    /// Duration in seconds; `None` for unknown or live items.
    pub duration_secs: Option<i64>,
    /// Live-start timestamp in milliseconds since epoch; `None` unless live.
    pub live_since_ms: Option<i64>,
    /// Concurrent viewer count; `None` when unknown.
    pub viewers: Option<i64>,
}

/// A handle to a channel, enough for a source to address it.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ChannelRef {
    /// The channel's service.
    pub service: Service,
    /// The channel's service-specific id (e.g. a YouTube `UC...` id).
    pub id: String,
    /// Login or handle (Twitch login, YouTube `@handle`); `None` when unknown.
    pub login_or_handle: Option<String>,
    /// Display name; `None` when unknown.
    pub name: Option<String>,
}

/// Whether a channel is live right now.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct LiveStatus {
    /// The channel's service-specific id.
    pub channel_id: String,
    /// Whether the channel is currently live.
    pub live: bool,
    /// The live stream's title; `None` when not live or unknown.
    pub title: Option<String>,
    /// Concurrent viewer count; `None` when unknown.
    pub viewers: Option<i64>,
    /// Live-start timestamp in milliseconds since epoch; `None` when unknown.
    pub started_ms: Option<i64>,
}

/// The format of a playback manifest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PlaybackFormat {
    /// A DASH manifest (`.mpd`).
    #[default]
    Dash,
    /// An HLS manifest (`.m3u8`).
    Hls,
}

/// Where to fetch the media for an item.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Playback {
    /// The URL (or path) of the media manifest.
    pub manifest_url: String,
    /// Whether the media is live.
    pub is_live: bool,
    /// The manifest format.
    pub format: PlaybackFormat,
}
