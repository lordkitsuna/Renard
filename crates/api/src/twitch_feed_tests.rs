//! The Twitch feed values as web feed items (twitch-feed-1).

use serde_json::json;

use super::twitch_stream_item;

#[test]
fn a_live_stream_links_to_the_channel_and_counts_as_live() {
    let item = twitch_stream_item(&json!({
        "kind": "live", "login": "chan", "title": "Now", "viewers": 120,
        "startedMs": 5_000, "uploaderName": "Chan", "thumbnail": "/proxy/t.jpg",
    }))
    .expect("an item");
    assert_eq!(item.url.as_deref(), Some("/ui/tw/chan"));
    assert_eq!(item.uploader_url.as_deref(), Some("/ui/tw/chan"));
    assert!(item.is_live);
    assert_eq!(item.duration, -1);
    assert_eq!(item.views, 120);
    assert_eq!(item.uploaded, 5_000);
    assert_eq!(item.thumbnail.as_deref(), Some("/proxy/t.jpg"));
}

#[test]
fn a_vod_links_to_the_vod_page() {
    let item = twitch_stream_item(&json!({
        "kind": "vod", "login": "chan", "vodId": "2611", "duration": 3_600,
        "views": 9, "startedMs": 1_000,
    }))
    .expect("an item");
    assert_eq!(item.url.as_deref(), Some("/ui/tw/v/2611"));
    assert!(!item.is_live);
    assert_eq!(item.duration, 3_600);
    assert_eq!(item.views, 9);
    assert_eq!(item.title.as_deref(), Some("Untitled broadcast"));
    assert_eq!(
        item.uploader_name.as_deref(),
        Some("chan"),
        "the login names it"
    );
}

/// A finished broadcast without a VOD links to the channel; its unknown
/// length is 0, never the -1 the feed reads as live.
#[test]
fn an_ended_broadcast_is_not_live() {
    let item = twitch_stream_item(&json!({ "kind": "ended", "login": "chan", "startedMs": 1 }))
        .expect("an item");
    assert_eq!(item.url.as_deref(), Some("/ui/tw/chan"));
    assert_eq!(item.duration, 0);
    assert!(!item.is_live);

    let odd = twitch_stream_item(&json!({ "kind": "vod", "login": "chan", "vodId": "x/../1" }))
        .expect("an item");
    assert_eq!(
        odd.url.as_deref(),
        Some("/ui/tw/chan"),
        "a bad VOD id is not linked"
    );
}

#[test]
fn no_login_no_item() {
    assert!(twitch_stream_item(&json!({ "kind": "vod", "vodId": "1" })).is_none());
    assert!(twitch_stream_item(&json!({ "kind": "vod", "login": "", "vodId": "1" })).is_none());
}
