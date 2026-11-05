use model::search::{ChannelItem, ContentItem, PlaylistItem};
use rustypipe::model::{PlaylistItem as RustyPlaylist, VideoItem, YouTubeItem};

use crate::convert::{best_thumbnail, stream_item_from_video_item};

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

/// The Piped playlist type: mix streams for auto-generated "RD" playlists.
fn playlist_type(id: &str) -> String {
    if id.starts_with("RD") {
        "MIX_STREAM".to_owned()
    } else {
        "NORMAL".to_owned()
    }
}
