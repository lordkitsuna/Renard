//! Conversion of rustypipe channel types into the Piped-Backend model types.
//!
//! Every function is pure: it only copies and rescales values, it never
//! touches the network. Fields that rustypipe cannot provide are left at
//! their "unknown" defaults (`-1`, `None`, empty).

use model::channel::{Channel, ChannelTab, ChannelTabPage, StreamsPage};
use model::search::ContentItem;
use rustypipe::model::paginator::Paginator;
use rustypipe::model::{Channel as RustyChannel, PlaylistItem as RustyPlaylist, VideoItem};
use serde::{Deserialize, Serialize};

use crate::convert::{best_thumbnail, stream_item_from_video_item};
use crate::extract_error::ExtractError;
use crate::search_convert::{
    encode_next, playlist_item_to_content_item, video_item_to_content_item,
};

/// Converts a rustypipe [`RustyChannel`] (fetched via `channel_videos`) into
/// a Piped [`Channel`].
pub fn channel(channel: &RustyChannel<Paginator<VideoItem>>) -> Channel {
    Channel {
        id: Some(channel.id.clone()),
        name: Some(channel.name.clone()),
        avatar_url: best_thumbnail(&channel.avatar),
        banner_url: best_thumbnail(&channel.banner),
        description: Some(channel.description.clone()),
        nextpage: encode_next(&channel.content, None, channel.visitor_data.as_deref()),
        subscriber_count: channel.subscriber_count.map_or(-1, |count| count as i64),
        verified: channel.verification.verified(),
        related_streams: related_streams(channel),
        tabs: tabs(channel),
    }
}

/// The first page of the channel's Videos tab: one stream item per video,
/// with the channel itself filling in the uploader when a video carries no
/// channel metadata of its own.
fn related_streams(channel: &RustyChannel<Paginator<VideoItem>>) -> Vec<ContentItem> {
    let mut items = Vec::with_capacity(channel.content.items.len());
    for video in &channel.content.items {
        items.push(related_stream_item(video, channel));
    }
    items
}

fn related_stream_item(
    video: &VideoItem,
    channel: &RustyChannel<Paginator<VideoItem>>,
) -> ContentItem {
    let mut stream = stream_item_from_video_item(video);
    if video.channel.is_none() {
        stream.uploader_name = Some(channel.name.clone());
        stream.uploader_url = Some(format!("/channel/{}", channel.id));
        stream.uploader_avatar = best_thumbnail(&channel.avatar);
    }
    ContentItem::Stream(stream)
}

/// The channel's tabs other than Videos, each carrying its opaque data.
fn tabs(channel: &RustyChannel<Paginator<VideoItem>>) -> Vec<ChannelTab> {
    let mut tabs = Vec::new();
    if channel.has_shorts {
        tabs.push(tab("shorts", channel.id.clone()));
    }
    if channel.has_live {
        tabs.push(tab("livestreams", channel.id.clone()));
    }
    tabs.push(tab("playlists", channel.id.clone()));
    tabs
}

fn tab(name: &str, channel_id: String) -> ChannelTab {
    ChannelTab {
        name: name.to_owned(),
        data: encode_tab_data(&channel_id, name),
    }
}

/// Converts the next page of the channel's Videos tab.
pub fn channel_page(
    paginator: &Paginator<VideoItem>,
    fallback_visitor_data: Option<&str>,
) -> StreamsPage {
    StreamsPage {
        nextpage: encode_next(paginator, None, fallback_visitor_data),
        related_streams: paginator
            .items
            .iter()
            .map(video_item_to_content_item)
            .collect(),
    }
}

/// Converts a page of a video tab (shorts or livestreams).
pub fn channel_tab_page(
    paginator: &Paginator<VideoItem>,
    fallback_visitor_data: Option<&str>,
) -> ChannelTabPage {
    ChannelTabPage {
        nextpage: encode_next(paginator, None, fallback_visitor_data),
        content: paginator
            .items
            .iter()
            .map(video_item_to_content_item)
            .collect(),
    }
}

/// Converts a page of the playlists tab.
pub fn playlist_tab_page(
    paginator: &Paginator<RustyPlaylist>,
    fallback_visitor_data: Option<&str>,
) -> ChannelTabPage {
    ChannelTabPage {
        nextpage: encode_next(paginator, None, fallback_visitor_data),
        content: paginator
            .items
            .iter()
            .map(playlist_item_to_content_item)
            .collect(),
    }
}

/// Encodes a channel tab data field (the channel ID and the tab name).
pub fn encode_tab_data(channel_id: &str, tab: &str) -> String {
    let data = TabData {
        channel_id: channel_id.to_owned(),
        tab: tab.to_owned(),
    };
    serde_json::to_string(&data).expect("TabData serializes to JSON")
}

/// Decodes a channel tab data field produced by [`encode_tab_data`].
pub fn decode_tab_data(data: &str) -> Result<TabData, ExtractError> {
    serde_json::from_str(data).map_err(|_| ExtractError::BadTabData)
}

/// A channel tab data field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TabData {
    /// The channel the tab belongs to.
    #[serde(rename = "channelId")]
    pub channel_id: String,
    /// The tab name ("shorts", "livestreams" or "playlists").
    pub tab: String,
}

#[cfg(test)]
mod tests;
