//! Conversion of rustypipe channel types into the Piped-Backend model types.
//!
//! Every function is pure: it only copies and rescales values, it never
//! touches the network. Fields that rustypipe cannot provide are left at
//! their "unknown" defaults (`-1`, `None`, empty).

use model::channel::{Channel, ChannelPage, ChannelTab, ChannelTabPage};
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
) -> ChannelPage {
    ChannelPage {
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
mod tests {
    use super::*;

    fn fixture_channel(
        has_shorts: bool,
        has_live: bool,
        subscriber_count: Option<u64>,
    ) -> RustyChannel<Paginator<VideoItem>> {
        serde_json::from_value(serde_json::json!({
            "id": "UCtest",
            "name": "Test Channel",
            "handle": "@testhandle",
            "subscriber_count": subscriber_count,
            "video_count": 42,
            "avatar": [
                { "url": "https://example.com/av-small.jpg", "width": 80, "height": 80 },
                { "url": "https://example.com/av-large.jpg", "width": 480, "height": 480 }
            ],
            "verification": "verified",
            "description": "A test channel description",
            "tags": ["test"],
            "banner": [
                { "url": "https://example.com/banner.jpg", "width": 1128, "height": 752 }
            ],
            "has_shorts": has_shorts,
            "has_live": has_live,
            "visitor_data": "channel-vd",
            "content": {
                "count": 20,
                "items": [
                    {
                        "id": "vid01",
                        "name": "First video",
                        "duration": 60,
                        "thumbnail": [
                            { "url": "https://example.com/v1.jpg", "width": 120, "height": 90 }
                        ],
                        "channel": null,
                        "publish_date": "2026-10-01T00:00:00Z",
                        "publish_date_txt": "1 day ago",
                        "view_count": 100,
                        "is_live": false,
                        "is_short": false,
                        "is_upcoming": false,
                        "short_description": "Video text"
                    }
                ],
                "ctoken": "channel-ctoken",
                "visitor_data": null,
                "endpoint": "browse",
                "authenticated": false
            }
        }))
        .expect("valid channel JSON")
    }

    #[test]
    fn converts_channel_fields() {
        let result = fixture_channel(true, false, Some(1234));
        let page = channel(&result);
        assert_eq!(page.id.as_deref(), Some("UCtest"));
        assert_eq!(page.name.as_deref(), Some("Test Channel"));
        assert_eq!(
            page.avatar_url.as_deref(),
            Some("https://example.com/av-large.jpg"),
            "the largest avatar wins"
        );
        assert_eq!(
            page.banner_url.as_deref(),
            Some("https://example.com/banner.jpg")
        );
        assert_eq!(
            page.description.as_deref(),
            Some("A test channel description")
        );
        assert_eq!(page.subscriber_count, 1234);
        assert!(page.verified, "channel is verified");
        assert!(
            page.nextpage.is_some(),
            "next page encoded when a ctoken is present"
        );
    }

    #[test]
    fn unknown_subscriber_count_is_minus_one() {
        let result = fixture_channel(false, false, None);
        let page = channel(&result);
        assert_eq!(page.subscriber_count, -1, "hidden subscribers map to -1");
    }

    #[test]
    fn item_without_channel_gets_channel_uploader() {
        let result = fixture_channel(false, false, Some(1234));
        let page = channel(&result);
        assert_eq!(page.related_streams.len(), 1, "one item converted");
        let ContentItem::Stream(stream) = &page.related_streams[0] else {
            panic!("expected a stream item");
        };
        assert_eq!(stream.url.as_deref(), Some("/watch?v=vid01"));
        assert_eq!(
            stream.uploader_name.as_deref(),
            Some("Test Channel"),
            "uploader name falls back to the channel name"
        );
        assert_eq!(
            stream.uploader_url.as_deref(),
            Some("/channel/UCtest"),
            "uploader url falls back to the channel url"
        );
        assert_eq!(
            stream.uploader_avatar.as_deref(),
            Some("https://example.com/av-large.jpg"),
            "uploader avatar falls back to the channel avatar"
        );
    }

    #[test]
    fn tabs_follow_channel_flags() {
        let both = channel(&fixture_channel(true, true, Some(1)));
        let names: Vec<&str> = both.tabs.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(
            names,
            vec!["shorts", "livestreams", "playlists"],
            "all tabs present when the channel has shorts and live"
        );
        let none = channel(&fixture_channel(false, false, Some(1)));
        let names: Vec<&str> = none.tabs.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, vec!["playlists"], "only the playlists tab remains");
    }

    #[test]
    fn tab_data_round_trips() {
        for tab in ["shorts", "livestreams", "playlists"] {
            let token = encode_tab_data("UCtest", tab);
            let decoded = decode_tab_data(&token).expect("token round-trips");
            assert_eq!(decoded.channel_id, "UCtest");
            assert_eq!(decoded.tab, tab);
        }
        let page = channel(&fixture_channel(true, false, Some(1)));
        let tab = page
            .tabs
            .iter()
            .find(|t| t.name == "playlists")
            .expect("playlists tab present");
        let decoded = decode_tab_data(&tab.data).expect("tab data decodes");
        assert_eq!(decoded.channel_id, "UCtest");
        assert_eq!(decoded.tab, "playlists");
    }

    #[test]
    fn decode_tab_data_rejects_garbage() {
        assert!(
            matches!(
                decode_tab_data("not a token"),
                Err(ExtractError::BadTabData)
            ),
            "garbage decodes to BadTabData"
        );
    }

    #[test]
    fn channel_page_maps_items_and_nextpage() {
        let result = fixture_channel(false, false, Some(1));
        let page = channel_page(&result.content, result.visitor_data.as_deref());
        assert_eq!(page.related_streams.len(), 1, "one item converted");
        let ContentItem::Stream(stream) = &page.related_streams[0] else {
            panic!("expected a stream item");
        };
        assert_eq!(stream.url.as_deref(), Some("/watch?v=vid01"));
        assert!(
            page.nextpage.is_some(),
            "next page encoded when a ctoken is present"
        );
    }
}
