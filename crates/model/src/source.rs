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

/// A channel's display data (lib-3): what a library shows for a folder.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ChannelMeta {
    /// The channel's service-specific id.
    pub channel_id: String,
    /// Display name.
    pub name: Option<String>,
    /// Login or handle.
    pub handle: Option<String>,
    /// Avatar image URL.
    pub avatar_url: Option<String>,
    /// Banner image URL.
    pub banner_url: Option<String>,
    /// The channel's about text.
    pub description: Option<String>,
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
    /// The channel's display name, when the answer carried it (lib-4).
    pub name: Option<String>,
    /// The channel's avatar URL, when the answer carried it.
    pub avatar_url: Option<String>,
    /// The live stream's game or category.
    pub game: Option<String>,
    /// The VOD the live stream is being recorded into (lib-5).
    pub vod_id: Option<String>,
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

/// One video quality variant of a live HLS master playlist.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveVariant {
    /// The selector label: the upstream quality name ("1080p60", "audio_only")
    /// or a fallback ("auto", "v2").
    pub label: String,
    /// The variant height in pixels; 0 for audio-only variants.
    pub height: i32,
    /// The variant width in pixels; 0 for audio-only variants.
    pub width: i32,
    /// The peak bandwidth in bits per second.
    pub bandwidth: i64,
    /// The frame rate; 0 when the playlist does not state one.
    pub frame_rate: f64,
    /// Whether the variant carries audio without video.
    pub audio_only: bool,
    /// The absolute upstream URL of the variant playlist.
    pub url: String,
}

/// Live playback for a channel: metadata plus a fetched HLS master playlist
/// with its parsed variants.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LivePlayback {
    /// The channel's numeric id as the source knows it.
    pub channel_id: String,
    /// The channel's login as the source knows it.
    pub login: String,
    /// The channel's display name.
    pub channel_name: Option<String>,
    /// The stream title.
    pub title: Option<String>,
    /// The game or category being streamed.
    pub game: Option<String>,
    /// Current viewer count.
    pub viewers: Option<i64>,
    /// When the stream started, in epoch milliseconds.
    pub started_ms: Option<i64>,
    /// The absolute upstream URL the master playlist was fetched from
    /// (the base for resolving its variant URLs).
    pub master_url: String,
    /// The raw master playlist text.
    pub master: String,
    /// The variants parsed from the master playlist.
    pub variants: Vec<LiveVariant>,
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
