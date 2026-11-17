//! Piped-compatible playlist JSON types.
//!
//! Mirrors the field names and JSON casing of Piped-Backend's playlist
//! response (`GET /playlist/{id}` and its nextpage response) so the frontend
//! receives the same shape as from a Piped instance.

use crate::search::ContentItem;
use serde::{Deserialize, Serialize};

/// A Piped playlist page (Piped `Playlist`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Playlist {
    /// Playlist name.
    pub name: Option<String>,
    /// Playlist thumbnail URL.
    pub thumbnail_url: Option<String>,
    /// Playlist description.
    pub description: Option<String>,
    /// Playlist banner URL.
    pub banner_url: Option<String>,
    /// Token for the next page of `related_streams`, `null` when there is no more.
    pub nextpage: Option<String>,
    /// Name of the channel that owns the playlist.
    pub uploader: Option<String>,
    /// URL of the channel that owns the playlist (e.g. "/channel/UC...").
    pub uploader_url: Option<String>,
    /// Avatar URL of the channel that owns the playlist.
    pub uploader_avatar: Option<String>,
    /// Number of videos in the playlist; 0 when unknown.
    pub videos: i32,
    /// First page of the playlist's videos.
    #[serde(default, deserialize_with = "crate::serde_support::null_as_default")]
    pub related_streams: Vec<ContentItem>,
}
