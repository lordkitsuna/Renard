//! Piped-compatible channel JSON types.
//!
//! These structs mirror the field names and JSON casing of Piped-Backend's
//! channel responses (`Channel` for `GET /channel/{id}` and `GET /user/{name}`,
//! the nextpage and tabs responses) so the frontend receives the same shape
//! as it would from a Piped instance.

use crate::search::ContentItem;
use serde::{Deserialize, Serialize};

/// A Piped channel page (Piped `Channel`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Channel {
    /// Channel ID (e.g. "UC...").
    pub id: Option<String>,
    /// Channel name.
    pub name: Option<String>,
    /// Channel avatar URL.
    pub avatar_url: Option<String>,
    /// Channel banner URL.
    pub banner_url: Option<String>,
    /// Channel description.
    pub description: Option<String>,
    /// Token for the next page of `related_streams`, `null` when there is no more.
    pub nextpage: Option<String>,
    /// Subscriber count; -1 when unknown.
    pub subscriber_count: i64,
    /// Whether the channel is verified.
    pub verified: bool,
    /// First page of the channel's Videos tab.
    #[serde(default, deserialize_with = "crate::serde_support::null_as_default")]
    pub related_streams: Vec<ContentItem>,
    /// Channel tabs other than Videos.
    #[serde(default, deserialize_with = "crate::serde_support::null_as_default")]
    pub tabs: Vec<ChannelTab>,
}

/// A channel tab offered on the channel page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ChannelTab {
    /// Tab name (e.g. "shorts", "livestreams", "playlists").
    pub name: String,
    /// Opaque data to send back in the tab request.
    pub data: String,
}

/// A page of the channel's Videos tab (Piped nextpage response).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct StreamsPage {
    /// Token for the next page, `null` when there is no more.
    pub nextpage: Option<String>,
    /// The page's streams.
    #[serde(default, deserialize_with = "crate::serde_support::null_as_default")]
    pub related_streams: Vec<ContentItem>,
}

/// A page of a channel tab's items (Piped tab response).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ChannelTabPage {
    /// Token for the next page, `null` when there is no more.
    pub nextpage: Option<String>,
    /// The page's items.
    #[serde(default, deserialize_with = "crate::serde_support::null_as_default")]
    pub content: Vec<ContentItem>,
}
