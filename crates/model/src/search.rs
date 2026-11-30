//! Piped-compatible search result JSON types.
//!
//! These structs mirror the field names and JSON casing of Piped-Backend's
//! `SearchResults`, `ChannelItem` and `PlaylistItem` (stream items are the
//! existing `StreamItem`) so the frontend receives the same shape as it
//! would from a Piped instance.

use crate::streams::StreamItem;
use serde::{Deserialize, Serialize};
use std::str::FromStr;
use thiserror::Error;

/// A Piped search response (Piped `SearchResults`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct SearchResult {
    /// All items.
    #[serde(default, deserialize_with = "crate::serde_support::null_as_default")]
    pub items: Vec<ContentItem>,
    /// Token for the next search page, `null` when there is no more.
    pub nextpage: Option<String>,
    /// A corrected query when YouTube auto-corrected, else `null`.
    pub suggestion: Option<String>,
    /// `true` when the search query was corrected by YouTube.
    pub corrected: bool,
}

/// A Piped search item: stream, channel or playlist.
///
/// Untagged: each shape carries its own `type` field, and the shapes share
/// no required fields, so a JSON object matches at most one variant.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ContentItem {
    Stream(StreamItem),
    Channel(ChannelItem),
    Playlist(PlaylistItem),
}

impl ContentItem {
    /// The item `type` field (`stream`, `channel` or `playlist`).
    pub fn type_name(&self) -> &'static str {
        match self {
            ContentItem::Stream(_) => "stream",
            ContentItem::Channel(_) => "channel",
            ContentItem::Playlist(_) => "playlist",
        }
    }
}

/// A Piped channel search item (Piped `ChannelItem`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ChannelItem {
    /// URL of the channel (e.g. "/channel/UC...").
    pub url: String,
    /// Always `"channel"`.
    #[serde(rename = "type")]
    pub r#type: String,
    /// Channel name.
    pub name: Option<String>,
    /// Channel avatar URL.
    pub thumbnail: String,
    /// Channel description.
    pub description: Option<String>,
    /// Subscriber count; -1 when unknown.
    pub subscribers: i64,
    /// Number of videos; -1 when unknown.
    pub videos: i64,
    /// Whether the channel is verified.
    pub verified: bool,
}

/// A Piped playlist search item (Piped `PlaylistItem`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistItem {
    /// URL of the playlist (e.g. "/playlist?list=...").
    pub url: String,
    /// Always `"playlist"`.
    #[serde(rename = "type")]
    pub r#type: String,
    /// Playlist name.
    pub name: Option<String>,
    /// Playlist thumbnail URL.
    pub thumbnail: String,
    /// Name of the uploader.
    pub uploader_name: Option<String>,
    /// URL of the uploader's channel page.
    pub uploader_url: Option<String>,
    /// Whether the uploader is verified.
    pub uploader_verified: bool,
    /// Playlist type (Piped `PlaylistType`, e.g. `"NORMAL"`).
    pub playlist_type: Option<String>,
    /// Number of videos; -1 when unknown.
    pub videos: i64,
}

/// A Piped search filter (the `filter` query parameter of `/search`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchFilter {
    /// All item types.
    All,
    /// Only videos (streams).
    Videos,
    /// Only channels.
    Channels,
    /// Only playlists.
    Playlists,
    /// Music songs.
    MusicSongs,
    /// Music videos.
    MusicVideos,
    /// Music albums.
    MusicAlbums,
    /// Music playlists.
    MusicPlaylists,
    /// Music artists.
    MusicArtists,
    /// Live streams (`streams`): videos restricted to live content.
    Streams,
    /// Shorts (`shorts`): closest supported behaviour is videos.
    Shorts,
    /// Films (`films`): closest supported behaviour is videos.
    Films,
    /// Shows (`shows`): closest supported behaviour is videos.
    Shows,
    /// Podcasts (`podcasts`): closest supported behaviour is videos.
    Podcasts,
}

impl SearchFilter {
    /// The filter value as sent in a `filter` query parameter.
    pub fn as_str(&self) -> &'static str {
        match self {
            SearchFilter::All => "all",
            SearchFilter::Videos => "videos",
            SearchFilter::Channels => "channels",
            SearchFilter::Playlists => "playlists",
            SearchFilter::MusicSongs => "music_songs",
            SearchFilter::MusicVideos => "music_videos",
            SearchFilter::MusicAlbums => "music_albums",
            SearchFilter::MusicPlaylists => "music_playlists",
            SearchFilter::MusicArtists => "music_artists",
            SearchFilter::Streams => "streams",
            SearchFilter::Shorts => "shorts",
            SearchFilter::Films => "films",
            SearchFilter::Shows => "shows",
            SearchFilter::Podcasts => "podcasts",
        }
    }

    /// Whether the filter asks for music items.
    pub fn is_music(&self) -> bool {
        matches!(
            self,
            SearchFilter::MusicSongs
                | SearchFilter::MusicVideos
                | SearchFilter::MusicAlbums
                | SearchFilter::MusicPlaylists
                | SearchFilter::MusicArtists
        )
    }
}

/// A `filter` query parameter that is not a known search filter.
#[derive(Debug, Error)]
#[error("unknown search filter: {0}")]
pub struct InvalidSearchFilter(String);

impl FromStr for SearchFilter {
    type Err = InvalidSearchFilter;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let filter = match value {
            "all" => SearchFilter::All,
            "videos" => SearchFilter::Videos,
            "channels" => SearchFilter::Channels,
            "playlists" => SearchFilter::Playlists,
            "music_songs" => SearchFilter::MusicSongs,
            "music_videos" => SearchFilter::MusicVideos,
            "music_albums" => SearchFilter::MusicAlbums,
            "music_playlists" => SearchFilter::MusicPlaylists,
            "music_artists" => SearchFilter::MusicArtists,
            "streams" => SearchFilter::Streams,
            "shorts" => SearchFilter::Shorts,
            "films" => SearchFilter::Films,
            "shows" => SearchFilter::Shows,
            "podcasts" => SearchFilter::Podcasts,
            _ => return Err(InvalidSearchFilter(value.to_owned())),
        };
        Ok(filter)
    }
}
