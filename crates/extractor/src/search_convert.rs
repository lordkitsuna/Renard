//! Conversion of rustypipe search types into the Piped-Backend model types.
//!
//! Every function is pure: it only copies and rescales values, it never
//! touches the network. Fields that rustypipe cannot provide are left at
//! their "unknown" defaults (`-1`, `None`, empty).

use model::search::{ChannelItem, ContentItem, PlaylistItem, SearchResult};
use rustypipe::model::paginator::{ContinuationEndpoint, Paginator};
use rustypipe::model::{PlaylistItem as RustyPlaylist, VideoItem, YouTubeItem};
use rustypipe::param::search_filter::ItemType;
use serde::Deserialize;
use serde::Serialize;

use crate::convert::{best_thumbnail, stream_item_from_video_item};
use crate::extract_error::ExtractError;

/// Converts a rustypipe [`YouTubeItem`] into a Piped search item.
pub fn content_item(item: &YouTubeItem) -> ContentItem {
    match item {
        YouTubeItem::Video(video) => video_item_to_content_item(video),
        YouTubeItem::Channel(channel) => ContentItem::Channel(ChannelItem {
            url: format!("/channel/{}", channel.id),
            r#type: "channel".to_owned(),
            name: Some(channel.name.clone()),
            thumbnail: best_thumbnail(&channel.avatar).unwrap_or_default(),
            description: Some(channel.short_description.clone()),
            subscribers: channel.subscriber_count.map_or(-1, |count| count as i64),
            videos: -1,
            verified: channel.verification.verified(),
        }),
        YouTubeItem::Playlist(playlist) => playlist_item_to_content_item(playlist),
    }
}

/// Converts a rustypipe [`VideoItem`] into a Piped stream item.
pub fn video_item_to_content_item(item: &VideoItem) -> ContentItem {
    ContentItem::Stream(stream_item_from_video_item(item))
}

/// Converts a rustypipe [`RustyPlaylist`] into a Piped playlist item.
pub fn playlist_item_to_content_item(playlist: &RustyPlaylist) -> ContentItem {
    ContentItem::Playlist(PlaylistItem {
        url: format!("/playlist?list={}", playlist.id),
        r#type: "playlist".to_owned(),
        name: Some(playlist.name.clone()),
        thumbnail: best_thumbnail(&playlist.thumbnail).unwrap_or_default(),
        uploader_name: playlist
            .channel
            .as_ref()
            .map(|channel| channel.name.clone()),
        uploader_url: playlist
            .channel
            .as_ref()
            .map(|channel| format!("/channel/{}", channel.id)),
        uploader_verified: playlist
            .channel
            .as_ref()
            .is_some_and(|channel| channel.verification.verified()),
        playlist_type: Some(playlist_type(&playlist.id)),
        videos: playlist.video_count.map_or(-1, |count| count as i64),
    })
}

/// Encodes the continuation of a search page as a next-page token, using
/// `fallback_visitor_data` when the paginator carries no visitor data of its
/// own.
///
/// Returns `None` when there is no continuation token.
pub fn encode_next<T>(
    paginator: &Paginator<T>,
    item_type: Option<ItemTypeToken>,
    fallback_visitor_data: Option<&str>,
) -> Option<String> {
    let ctoken = paginator.ctoken.clone()?;
    let next = NextPage {
        ctoken,
        endpoint: paginator.endpoint,
        visitor_data: paginator
            .visitor_data
            .clone()
            .or_else(|| fallback_visitor_data.map(str::to_owned)),
        item_type,
    };
    Some(serde_json::to_string(&next).expect("NextPage serializes to JSON"))
}

/// Decodes a next-page token produced by [`encode_next`].
pub fn decode_next(nextpage: &str) -> Result<NextPage, ExtractError> {
    serde_json::from_str(nextpage).map_err(|_| ExtractError::BadNextPage)
}

/// Builds a Piped [`SearchResult`] from a rustypipe search page, keeping only
/// the item type in `item_type` (`None` keeps everything).
pub fn search_result(
    paginator: &Paginator<YouTubeItem>,
    item_type: Option<ItemType>,
    corrected_query: Option<&str>,
    fallback_visitor_data: Option<&str>,
) -> SearchResult {
    let mut items = Vec::with_capacity(paginator.items.len());
    for item in &paginator.items {
        if matches_type(item, item_type) {
            items.push(content_item(item));
        }
    }
    SearchResult {
        items,
        nextpage: encode_next(
            paginator,
            item_type.map(ItemTypeToken::from_item_type),
            fallback_visitor_data,
        ),
        suggestion: corrected_query.map(str::to_owned),
        corrected: corrected_query.is_some(),
    }
}

/// Whether `item` is the requested type; every item passes when no type is
/// requested.
fn matches_type(item: &YouTubeItem, item_type: Option<ItemType>) -> bool {
    let Some(item_type) = item_type else {
        return true;
    };
    matches!(
        (item, item_type),
        (YouTubeItem::Video(_), ItemType::Video)
            | (YouTubeItem::Channel(_), ItemType::Channel)
            | (YouTubeItem::Playlist(_), ItemType::Playlist)
    )
}

/// The Piped playlist type: mix streams for auto-generated "RD" playlists.
fn playlist_type(id: &str) -> String {
    if id.starts_with("RD") {
        "MIX_STREAM".to_owned()
    } else {
        "NORMAL".to_owned()
    }
}

/// A search continuation token handed back to the client.
#[derive(Debug, Serialize, Deserialize)]
pub struct NextPage {
    /// The continuation token to pass back to YouTube.
    pub ctoken: String,
    /// The continuation endpoint to resume on.
    pub endpoint: ContinuationEndpoint,
    /// Visitor data to pass back to YouTube, if any.
    pub visitor_data: Option<String>,
    /// The requested item type, so the next page keeps the same filter.
    #[serde(default)]
    pub item_type: Option<ItemTypeToken>,
}

/// The item type inside a next-page token (rustypipe's `ItemType` is not
/// serde-compatible).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ItemTypeToken {
    /// Only videos.
    Video,
    /// Only channels.
    Channel,
    /// Only playlists.
    Playlist,
}

impl ItemTypeToken {
    /// The token for a rustypipe item type.
    pub fn from_item_type(item_type: ItemType) -> Self {
        match item_type {
            ItemType::Video => Self::Video,
            ItemType::Channel => Self::Channel,
            ItemType::Playlist => Self::Playlist,
        }
    }

    /// The rustypipe item type this token encodes.
    pub fn to_item_type(self) -> ItemType {
        match self {
            Self::Video => ItemType::Video,
            Self::Channel => ItemType::Channel,
            Self::Playlist => ItemType::Playlist,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn video_item() -> YouTubeItem {
        serde_json::from_value(serde_json::json!({
            "Video": {
                "id": "abc123def45",
                "name": "Video Title",
                "duration": 42,
                "thumbnail": [
                    { "url": "https://example.com/rel.jpg", "width": 120, "height": 90 }
                ],
                "channel": {
                    "id": "UCy",
                    "name": "A Channel",
                    "avatar": [
                        { "url": "https://example.com/av.jpg", "width": 80, "height": 80 }
                    ],
                    "verification": "verified",
                    "subscriber_count": 1000
                },
                "publish_date": "2026-10-01T00:00:00Z",
                "publish_date_txt": "2 days ago",
                "view_count": 500,
                "is_live": false,
                "is_short": false,
                "is_upcoming": false,
                "short_description": "Some text"
            }
        }))
        .expect("valid video item JSON")
    }

    fn channel_item() -> YouTubeItem {
        serde_json::from_value(serde_json::json!({
            "Channel": {
                "id": "UCabc",
                "name": "Channel Name",
                "avatar": [
                    { "url": "https://example.com/c-small.jpg", "width": 90, "height": 90 },
                    { "url": "https://example.com/c.jpg", "width": 250, "height": 250 }
                ],
                "verification": "verified",
                "subscriber_count": 2500,
                "short_description": "Channel text"
            }
        }))
        .expect("valid channel item JSON")
    }

    fn playlist_item(id: &str) -> YouTubeItem {
        serde_json::from_value(serde_json::json!({
            "Playlist": {
                "id": id,
                "name": "Playlist Name",
                "thumbnail": [
                    { "url": "https://example.com/p.jpg", "width": 400, "height": 200 }
                ],
                "channel": {
                    "id": "UCy",
                    "name": "A Channel",
                    "avatar": [
                        { "url": "https://example.com/av.jpg", "width": 80, "height": 80 }
                    ],
                    "verification": "verified",
                    "subscriber_count": 1000
                }
            }
        }))
        .expect("valid playlist item JSON")
    }

    fn paginator(ctoken: Option<&str>, visitor_data: Option<&str>) -> Paginator<YouTubeItem> {
        serde_json::from_value(serde_json::json!({
            "count": 20,
            "items": [
                {
                    "Channel": {
                        "id": "UCabc",
                        "name": "Channel Name",
                        "avatar": [],
                        "verification": "verified",
                        "subscriber_count": 2500,
                        "short_description": "Channel text"
                    }
                }
            ],
            "ctoken": ctoken,
            "visitor_data": visitor_data,
            "endpoint": "search",
            "authenticated": false
        }))
        .expect("valid paginator JSON")
    }

    #[test]
    fn converts_video_item() {
        let item = content_item(&video_item());
        assert_eq!(
            item.type_name(),
            "stream",
            "video converts to a stream item"
        );
        let ContentItem::Stream(stream) = item else {
            panic!("type check above passed");
        };
        assert_eq!(stream.url.as_deref(), Some("/watch?v=abc123def45"));
        assert_eq!(stream.r#type.as_deref(), Some("stream"));
        assert_eq!(
            stream.thumbnail.as_deref(),
            Some("https://example.com/rel.jpg")
        );
        assert_eq!(stream.uploader_url.as_deref(), Some("/channel/UCy"));
    }

    #[test]
    fn converts_channel_item() {
        let item = content_item(&channel_item());
        assert_eq!(
            item.type_name(),
            "channel",
            "channel converts to a channel item"
        );
        let ContentItem::Channel(channel) = item else {
            panic!("type check above passed");
        };
        assert_eq!(channel.url, "/channel/UCabc");
        assert_eq!(channel.r#type, "channel");
        assert_eq!(channel.thumbnail, "https://example.com/c.jpg");
        assert_eq!(channel.subscribers, 2500);
        assert_eq!(channel.videos, -1);
        assert!(channel.verified, "channel is verified");
    }

    #[test]
    fn converts_playlist_item() {
        let item = content_item(&playlist_item("PLabc"));
        assert_eq!(
            item.type_name(),
            "playlist",
            "playlist converts to a playlist item"
        );
        let ContentItem::Playlist(playlist) = item else {
            panic!("type check above passed");
        };
        assert_eq!(playlist.url, "/playlist?list=PLabc");
        assert_eq!(playlist.r#type, "playlist");
        assert_eq!(playlist.thumbnail, "https://example.com/p.jpg");
        assert_eq!(playlist.uploader_name.as_deref(), Some("A Channel"));
        assert_eq!(playlist.uploader_url.as_deref(), Some("/channel/UCy"));
        assert!(playlist.uploader_verified, "uploader is verified");
        assert_eq!(playlist.playlist_type.as_deref(), Some("NORMAL"));
        assert_eq!(playlist.videos, -1);
    }

    #[test]
    fn rd_playlist_is_mix_stream() {
        let item = content_item(&playlist_item("RDCL123"));
        let ContentItem::Playlist(playlist) = item else {
            panic!("expected a playlist item");
        };
        assert_eq!(playlist.playlist_type.as_deref(), Some("MIX_STREAM"));
    }

    #[test]
    fn next_page_round_trips() {
        let paginator = paginator(Some("c-token"), Some("visitor"));
        let token = encode_next(&paginator, Some(ItemTypeToken::Video), None)
            .expect("token when a ctoken is present");
        let decoded = decode_next(&token).expect("token round-trips");
        assert_eq!(decoded.ctoken, "c-token");
        assert_eq!(decoded.visitor_data.as_deref(), Some("visitor"));
        assert_eq!(decoded.item_type, Some(ItemTypeToken::Video));
    }

    #[test]
    fn next_page_uses_fallback_visitor_data() {
        let paginator = paginator(Some("c-token"), None);
        let token = encode_next(&paginator, None, Some("fallback"))
            .expect("token when a ctoken is present");
        let decoded = decode_next(&token).expect("token round-trips");
        assert_eq!(decoded.visitor_data.as_deref(), Some("fallback"));
    }

    #[test]
    fn encode_next_without_ctoken_is_none() {
        let paginator = paginator(None, Some("visitor"));
        assert_eq!(
            encode_next(&paginator, None, Some("fallback")),
            None,
            "no ctoken encodes to None"
        );
    }

    #[test]
    fn decode_next_rejects_garbage() {
        assert!(
            matches!(decode_next("not a token"), Err(ExtractError::BadNextPage)),
            "garbage decodes to BadNextPage"
        );
    }

    #[test]
    fn search_result_maps_fields() {
        let paginator = paginator(Some("c-token"), None);
        let result = search_result(&paginator, None, Some("fixed query"), Some("vd"));
        assert_eq!(result.items.len(), 1, "one item converted");
        assert_eq!(result.suggestion.as_deref(), Some("fixed query"));
        assert!(result.corrected, "corrected set with a suggestion");
        assert!(
            result.nextpage.is_some(),
            "next page encoded when a ctoken is present"
        );
    }

    #[test]
    fn search_result_without_correction() {
        let paginator = paginator(Some("c-token"), None);
        let result = search_result(&paginator, None, None, None);
        assert_eq!(result.suggestion, None, "no suggestion");
        assert!(!result.corrected, "corrected false without a suggestion");
    }

    #[test]
    fn search_result_filters_by_item_type() {
        let paginator = paginator(Some("c-token"), None);
        let channels = search_result(&paginator, Some(ItemType::Channel), None, None);
        assert_eq!(channels.items.len(), 1, "the channel item matches");
        let videos = search_result(&paginator, Some(ItemType::Video), None, None);
        assert!(videos.items.is_empty(), "no videos in the page");
    }
}
