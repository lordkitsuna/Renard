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
///
/// # Panics
///
/// Never in practice: a struct of two strings always serializes.
pub fn encode_tab_data(channel_id: &str, tab: &str) -> String {
    let data = TabData {
        channel_id: channel_id.to_owned(),
        tab: tab.to_owned(),
    };
    serde_json::to_string(&data).expect("TabData serializes to JSON")
}

/// Decodes a channel tab data field produced by [`encode_tab_data`], and also
/// the two forms upstream clients send: the NewPipe/Piped tab-handler JSON
/// (`{"originalUrl":…,"url":…,"id":"UC…","contentFilters":["livestreams"],…}`)
/// and that same JSON base64-encoded, optionally as the upstream pair array
/// `[["live","UC…"]]`. The tab name is mapped to ours (`live`/`streams` →
/// `livestreams`); a tab we do not serve (`videos`, `channels`, music tabs)
/// and an id that is not a YouTube channel id are rejected.
pub fn decode_tab_data(data: &str) -> Result<TabData, ExtractError> {
    if let Ok(ours) = serde_json::from_str::<TabData>(data) {
        return Ok(ours);
    }
    let text = match decode_base64(data) {
        Some(decoded) => decoded,
        None => data.to_owned(),
    };
    if let Ok(pairs) = serde_json::from_str::<Vec<Vec<String>>>(&text)
        && let Some(data) = pair_tab_data(&pairs)
    {
        return Ok(data);
    }
    let handler: UpstreamTabHandler =
        serde_json::from_str(&text).map_err(|_| ExtractError::BadTabData)?;
    let tab = upstream_tab_name(handler.content_filters.first().map(String::as_str))?;
    let channel_id = handler
        .id
        .as_deref()
        .filter(|id| is_channel_id(id))
        .or_else(|| {
            handler
                .url
                .as_deref()
                .and_then(channel_id_from_url)
                .filter(|id| is_channel_id(id))
        })
        .ok_or(ExtractError::BadTabData)?;
    Ok(TabData {
        channel_id: channel_id.to_owned(),
        tab: tab.to_owned(),
    })
}

/// The tab names upstream uses for the tabs we serve, mapped to ours. `None`
/// for the tabs we do not serve (`videos` is the channel page itself).
fn upstream_tab_name(name: Option<&str>) -> Result<&'static str, ExtractError> {
    let tab = match name.unwrap_or_default() {
        "shorts" => "shorts",
        "livestreams" | "live" | "streams" => "livestreams",
        "playlists" => "playlists",
        _ => return Err(ExtractError::BadTabData),
    };
    Ok(tab)
}

/// Reads the channel id and tab out of the upstream pair array form, where
/// each pair holds the tab name and the channel id in either order.
fn pair_tab_data(pairs: &[Vec<String>]) -> Option<TabData> {
    let pair = pairs.first()?;
    if pair.len() != 2 {
        return None;
    }
    let (channel_id, name) = match (pair[0].as_str(), pair[1].as_str()) {
        (first, second) if is_channel_id(first) => (first, second),
        (first, second) if is_channel_id(second) => (second, first),
        _ => return None,
    };
    let tab = upstream_tab_name(Some(name)).ok()?;
    Some(TabData {
        channel_id: channel_id.to_owned(),
        tab: tab.to_owned(),
    })
}

/// A YouTube channel id: 24 characters starting with `UC`. Other handle forms
/// (`/c/name`, `/@handle`) cannot be resolved by the tab endpoints.
fn is_channel_id(value: &str) -> bool {
    value.len() == 24 && value.starts_with("UC")
}

/// The channel id in a YouTube channel URL, or `None`.
fn channel_id_from_url(url: &str) -> Option<&str> {
    for marker in ["/channel/", "/user/", "/c/", "/@"] {
        if let Some(rest) = url.split(marker).nth(1) {
            let segment = rest.split(['?', '/', '#']).next().unwrap_or_default();
            if !segment.is_empty() {
                return Some(segment);
            }
        }
    }
    None
}

/// The fields of the upstream (NewPipe `ListLinkHandler`) tab handler we need.
#[derive(Debug, Deserialize)]
struct UpstreamTabHandler {
    #[serde(default, rename = "id")]
    id: Option<String>,
    #[serde(default, rename = "url")]
    url: Option<String>,
    #[serde(default, rename = "contentFilters", alias = "content_filters")]
    content_filters: Vec<String>,
}

/// Decodes standard or URL-safe base64, with or without padding, into UTF-8
/// text. `None` when `value` is not base64 text at all (which is how the
/// plain JSON forms are told apart).
fn decode_base64(value: &str) -> Option<String> {
    const CHARS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let value = value.trim();
    if value.len() < 4 || value.len() % 4 == 1 {
        return None;
    }
    let mut bits: u32 = 0;
    let mut filled = 0_u32;
    let mut bytes = Vec::with_capacity(value.len() / 4 * 3);
    for ch in value.chars() {
        if ch == '=' {
            break;
        }
        let index = match ch {
            '-' => CHARS.find('+'),
            '_' => CHARS.find('/'),
            other => CHARS.find(other),
        }?;
        bits = (bits << 6) | index as u32;
        filled += 6;
        if filled >= 8 {
            filled -= 8;
            bytes.push(((bits >> filled) & 0xFF) as u8);
        }
    }
    std::str::from_utf8(&bytes).map(str::to_owned).ok()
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
