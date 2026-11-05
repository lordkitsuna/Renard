use crate::extract_error::ExtractError;
use crate::search_convert::items::content_item;
use crate::search_convert::next_page::ItemTypeToken;
use model::search::ContentItem;
use rustypipe::model::YouTubeItem;
use rustypipe::model::paginator::Paginator;
use rustypipe::param::search_filter::ItemType;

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
    let token =
        encode_next(&paginator, None, Some("fallback")).expect("token when a ctoken is present");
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
