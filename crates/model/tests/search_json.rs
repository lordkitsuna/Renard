//! JSON contract tests for the /search types.
//!
//! Serialized key sets must equal the field names of the Java classes they
//! mirror (reference/Piped-Backend, me/kavin/piped/utils/obj/). The backend
//! serializes nulls, so a default value carries every key.

use model::search::{ChannelItem, ContentItem, PlaylistItem, SearchFilter, SearchResult};
use model::streams::StreamItem;

/// Serialized object keys of `value`, sorted.
fn keys<T: serde::Serialize>(value: &T) -> Vec<String> {
    let value = serde_json::to_value(value).expect("serializes");
    let object = value.as_object().expect("is an object");
    let mut keys: Vec<String> = object.keys().cloned().collect();
    keys.sort();
    keys
}

/// Java field names from the mirrored classes, sorted.
fn expected(names: &[&str]) -> Vec<String> {
    let mut names: Vec<String> = names.iter().map(|name| name.to_string()).collect();
    names.sort();
    names
}

#[test]
fn channel_item_keys() {
    assert_eq!(
        keys(&ChannelItem::default()),
        expected(&[
            "url",
            "type",
            "name",
            "thumbnail",
            "description",
            "subscribers",
            "videos",
            "verified",
        ])
    );
}

#[test]
fn playlist_item_keys() {
    assert_eq!(
        keys(&PlaylistItem::default()),
        expected(&[
            "url",
            "type",
            "name",
            "thumbnail",
            "uploaderName",
            "uploaderUrl",
            "uploaderVerified",
            "playlistType",
            "videos",
        ])
    );
}

#[test]
fn search_result_round_trips_all_item_kinds() {
    let result = SearchResult {
        items: vec![
            ContentItem::Stream(StreamItem {
                url: Some("/watch?v=abc".to_owned()),
                r#type: Some("stream".to_owned()),
                title: Some("title".to_owned()),
                duration: 0,
                views: -1,
                uploaded: -1,
                ..Default::default()
            }),
            ContentItem::Channel(ChannelItem {
                url: "/channel/UCabc".to_owned(),
                r#type: "channel".to_owned(),
                name: Some("channel".to_owned()),
                thumbnail: "https://i.ytimg.com/abc".to_owned(),
                description: None,
                subscribers: -1,
                videos: -1,
                verified: true,
            }),
            ContentItem::Playlist(PlaylistItem {
                url: "/playlist?list=abc".to_owned(),
                r#type: "playlist".to_owned(),
                name: Some("playlist".to_owned()),
                thumbnail: "https://i.ytimg.com/abc".to_owned(),
                uploader_name: Some("uploader".to_owned()),
                uploader_url: Some("/channel/UCabc".to_owned()),
                uploader_verified: false,
                playlist_type: Some("NORMAL".to_owned()),
                videos: 3,
            }),
        ],
        nextpage: Some("next".to_owned()),
        suggestion: None,
        corrected: true,
    };
    let json = serde_json::to_value(&result).expect("serializes");
    assert_eq!(
        json["items"][0]["type"], "stream",
        "first item is the stream variant"
    );
    assert_eq!(
        json["items"][1]["type"], "channel",
        "second item is the channel variant"
    );
    assert_eq!(
        json["items"][2]["type"], "playlist",
        "third item is the playlist variant"
    );
    let back: SearchResult = serde_json::from_value(json).expect("deserializes");
    assert_eq!(back, result, "round-trips");
}

#[test]
fn filter_strings_round_trip() {
    let names = [
        "all",
        "videos",
        "channels",
        "playlists",
        "music_songs",
        "music_videos",
        "music_albums",
        "music_playlists",
        "music_artists",
    ];
    for name in &names {
        let filter: SearchFilter = name.parse().expect("parses");
        assert_eq!(filter.as_str(), *name, "round-trips {name}");
    }
}

#[test]
fn unknown_filter_fails() {
    let result = "nope".parse::<SearchFilter>();
    assert!(result.is_err(), "unknown filter must fail");
}

#[test]
fn is_music_flags_only_music_filters() {
    let music = [
        "music_songs",
        "music_videos",
        "music_albums",
        "music_playlists",
        "music_artists",
    ];
    for name in &music {
        let filter: SearchFilter = name.parse().expect("parses");
        assert!(filter.is_music(), "{name} is a music filter");
    }
    let not_music = ["all", "videos", "channels", "playlists"];
    for name in &not_music {
        let filter: SearchFilter = name.parse().expect("parses");
        assert!(!filter.is_music(), "{name} is not a music filter");
    }
}
