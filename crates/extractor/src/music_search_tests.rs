//! Unit tests for the pure music search converters.
//!
//! The rustypipe item structs are `#[non_exhaustive]`, so the tests build
//! them by deserializing JSON instead of using struct literals.

use rustypipe::model::{AlbumItem, ArtistItem, MusicPlaylistItem, TrackItem};

use crate::music_search::{
    album_item_to_playlist_item, artist_item_to_channel_item, music_playlist_item_to_playlist_item,
    track_item_to_stream_item,
};

fn track_item() -> TrackItem {
    serde_json::from_str(
        r#"{
  "id": "dQw4w9WgXcQ",
  "name": "A Song",
  "duration": 212,
  "cover": [
    { "url": "small.jpg", "width": 120, "height": 120 },
    { "url": "large.jpg", "width": 640, "height": 640 }
  ],
  "artists": [{ "id": "UCy", "name": "An Artist" }],
  "artist_id": "UCy",
  "view_count": 5,
  "track_type": "track",
  "by_va": false
}"#,
    )
    .expect("valid TrackItem JSON")
}

fn album_with_playlist_id() -> AlbumItem {
    serde_json::from_str(
        r#"{
  "id": "MPREb_abc",
  "name": "An Album",
  "cover": [{ "url": "cover.jpg", "width": 300, "height": 300 }],
  "artists": [{ "id": "UCa", "name": "An Artist" }],
  "artist_id": "UCa",
  "album_type": "album",
  "year": 2024,
  "by_va": false,
  "playlist_id": "OLAK5uy_ab"
}"#,
    )
    .expect("valid AlbumItem JSON")
}

fn album_without_playlist_id() -> AlbumItem {
    serde_json::from_str(
        r#"{
  "id": "MPREb_abc",
  "name": "An Album",
  "cover": [{ "url": "cover.jpg", "width": 300, "height": 300 }],
  "artists": [{ "id": "UCa", "name": "An Artist" }],
  "artist_id": "UCa",
  "album_type": "album",
  "year": 2024,
  "by_va": false
}"#,
    )
    .expect("valid AlbumItem JSON")
}

fn playlist_item(with_channel: bool) -> MusicPlaylistItem {
    let channel = if with_channel {
        r#""channel": { "id": "UCp", "name": "A Channel" }"#
    } else {
        r#""channel": null"#
    };
    serde_json::from_str(&format!(
        r#"{{
  "id": "PL123",
  "name": "A Playlist",
  "thumbnail": [{{ "url": "thumb.jpg", "width": 300, "height": 300 }}],
  {channel},
  "track_count": 10,
  "from_ytm": true,
  "is_podcast": false
}}"#
    ))
    .expect("valid MusicPlaylistItem JSON")
}

fn artist_item(subscriber_count: Option<u64>) -> ArtistItem {
    let subscribers = match subscriber_count {
        Some(count) => format!("\"subscriber_count\": {count}"),
        None => "\"subscriber_count\": null".to_owned(),
    };
    serde_json::from_str(&format!(
        r#"{{
  "id": "UCa",
  "name": "An Artist",
  "avatar": [{{ "url": "avatar.jpg", "width": 300, "height": 300 }}],
  {subscribers}
}}"#
    ))
    .expect("valid ArtistItem JSON")
}

#[test]
fn track_maps_the_stream_fields() {
    let stream = track_item_to_stream_item(&track_item(), false);
    assert_eq!(stream.url.as_deref(), Some("/watch?v=dQw4w9WgXcQ"));
    assert_eq!(stream.r#type.as_deref(), Some("stream"));
    assert_eq!(stream.title.as_deref(), Some("A Song"));
    assert_eq!(stream.thumbnail.as_deref(), Some("large.jpg"));
    assert_eq!(stream.uploader_name.as_deref(), Some("An Artist"));
    assert_eq!(stream.uploader_url.as_deref(), Some("/channel/UCy"));
    assert_eq!(stream.duration, 212);
    assert_eq!(stream.uploaded, -1);
    assert!(!stream.uploader_verified);
    assert!(!stream.is_short);
}

#[test]
fn song_track_views_are_unknown() {
    let stream = track_item_to_stream_item(&track_item(), true);
    assert_eq!(stream.views, -1);
}

#[test]
fn video_track_views_come_from_the_track() {
    let stream = track_item_to_stream_item(&track_item(), false);
    assert_eq!(stream.views, 5);
}

#[test]
fn album_becomes_a_playlist_item() {
    let Some(playlist) = album_item_to_playlist_item(&album_with_playlist_id()) else {
        panic!("expected a playlist item");
    };
    assert_eq!(playlist.url, "/playlist?list=OLAK5uy_ab");
    assert_eq!(playlist.r#type, "playlist");
    assert_eq!(playlist.name.as_deref(), Some("An Album"));
    assert_eq!(playlist.thumbnail, "cover.jpg");
    assert_eq!(playlist.uploader_name.as_deref(), Some("An Artist"));
    assert_eq!(playlist.uploader_url.as_deref(), Some("/channel/UCa"));
    assert!(!playlist.uploader_verified);
    assert_eq!(playlist.playlist_type.as_deref(), Some("NORMAL"));
    assert_eq!(playlist.videos, -1);
}

#[test]
fn album_without_playlist_id_is_none() {
    assert_eq!(
        album_item_to_playlist_item(&album_without_playlist_id()),
        None
    );
}

#[test]
fn playlist_with_channel_keeps_the_uploader() {
    let playlist = music_playlist_item_to_playlist_item(&playlist_item(true));
    assert_eq!(playlist.url, "/playlist?list=PL123");
    assert_eq!(playlist.r#type, "playlist");
    assert_eq!(playlist.name.as_deref(), Some("A Playlist"));
    assert_eq!(playlist.thumbnail, "thumb.jpg");
    assert_eq!(playlist.uploader_name.as_deref(), Some("A Channel"));
    assert_eq!(playlist.uploader_url.as_deref(), Some("/channel/UCp"));
    assert_eq!(playlist.playlist_type.as_deref(), Some("NORMAL"));
    assert_eq!(playlist.videos, 10);
}

#[test]
fn playlist_without_channel_has_null_uploader() {
    let playlist = music_playlist_item_to_playlist_item(&playlist_item(false));
    assert_eq!(playlist.uploader_name, None);
    assert_eq!(playlist.uploader_url, None);
    assert!(!playlist.uploader_verified);
}

#[test]
fn artist_becomes_a_channel_item() {
    let channel = artist_item_to_channel_item(&artist_item(Some(42)));
    assert_eq!(channel.url, "/channel/UCa");
    assert_eq!(channel.r#type, "channel");
    assert_eq!(channel.name.as_deref(), Some("An Artist"));
    assert_eq!(channel.thumbnail, "avatar.jpg");
    assert_eq!(channel.description, None);
    assert_eq!(channel.subscribers, 42);
    assert_eq!(channel.videos, -1);
    assert!(channel.verified);
}

#[test]
fn artist_without_subscriber_count_is_unknown() {
    let channel = artist_item_to_channel_item(&artist_item(None));
    assert_eq!(channel.subscribers, -1);
}
