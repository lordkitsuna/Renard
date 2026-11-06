use super::*;

use model::search::ContentItem;

fn fixture_playlist(channel: Option<serde_json::Value>) -> RustyPlaylist {
    serde_json::from_value(serde_json::json!({
        "id": "PLtest",
        "name": "Test Playlist",
        "video_count": 7,
        "thumbnail": [
            { "url": "https://example.com/pl-small.jpg", "width": 120, "height": 90 },
            { "url": "https://example.com/pl-large.jpg", "width": 320, "height": 180 }
        ],
        "description": [
            { "Text": { "text": "A test playlist description" } }
        ],
        "channel": channel,
        "visitor_data": "playlist-vd",
        "videos": {
            "count": 20,
            "items": [
                {
                    "id": "vid01",
                    "name": "First video",
                    "duration": 60,
                    "thumbnail": [
                        { "url": "https://example.com/v1.jpg", "width": 120, "height": 90 }
                    ],
                    "channel": {
                        "id": "UCowner",
                        "name": "Owner",
                        "avatar": [],
                        "verification": "none"
                    },
                    "publish_date": "2026-10-01T00:00:00Z",
                    "publish_date_txt": "1 day ago",
                    "view_count": 100,
                    "is_live": false,
                    "is_short": false,
                    "is_upcoming": false,
                    "short_description": "Video text"
                }
            ],
            "ctoken": "playlist-ctoken",
            "visitor_data": null,
            "endpoint": "browse",
            "authenticated": false
        }
    }))
    .expect("valid playlist JSON")
}

fn owner_channel() -> serde_json::Value {
    serde_json::json!({ "id": "UCowner", "name": "Owner Channel" })
}

#[test]
fn converts_playlist_fields() {
    let page = playlist(&fixture_playlist(Some(owner_channel())));
    assert_eq!(page.name.as_deref(), Some("Test Playlist"));
    assert_eq!(
        page.thumbnail_url.as_deref(),
        Some("https://example.com/pl-large.jpg"),
        "the largest thumbnail wins"
    );
    assert_eq!(
        page.description.as_deref(),
        Some("A test playlist description")
    );
    assert_eq!(page.banner_url, None);
    assert_eq!(page.uploader.as_deref(), Some("Owner Channel"));
    assert_eq!(
        page.uploader_url.as_deref(),
        Some("/channel/UCowner"),
        "uploader url points at the channel"
    );
    assert_eq!(page.uploader_avatar, None, "ChannelId carries no avatar");
    assert_eq!(page.videos, 7);
    assert!(
        page.nextpage.is_some(),
        "next page encoded when a ctoken is present"
    );
}

#[test]
fn missing_or_empty_channel_has_no_uploader() {
    let no_channel = playlist(&fixture_playlist(None));
    assert_eq!(no_channel.uploader, None);
    assert_eq!(no_channel.uploader_url, None);

    let empty = fixture_playlist(Some(serde_json::json!({ "id": "UCowner", "name": "" })));
    assert_eq!(
        playlist(&empty).uploader,
        None,
        "an empty channel name maps to no uploader"
    );
}

#[test]
fn first_video_becomes_a_stream_item() {
    let page = playlist(&fixture_playlist(Some(owner_channel())));
    assert_eq!(page.related_streams.len(), 1, "one item converted");
    let ContentItem::Stream(stream) = &page.related_streams[0] else {
        panic!("expected a stream item");
    };
    assert_eq!(stream.url.as_deref(), Some("/watch?v=vid01"));
    assert_eq!(stream.uploader_name.as_deref(), Some("Owner"));
}

#[test]
fn playlist_page_converts_items_and_nextpage() {
    let fixture = fixture_playlist(Some(owner_channel()));
    let page = playlist_page(&fixture.videos, None);
    let nextpage = page.nextpage.expect("next page encoded");
    let decoded = crate::search_convert::decode_next(&nextpage).expect("token round-trips");
    assert_eq!(decoded.ctoken, "playlist-ctoken");
    assert_eq!(page.related_streams.len(), 1, "one item converted");
    let ContentItem::Stream(stream) = &page.related_streams[0] else {
        panic!("expected a stream item");
    };
    assert_eq!(stream.url.as_deref(), Some("/watch?v=vid01"));
}
