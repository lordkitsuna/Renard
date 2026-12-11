//! Conversion of rustypipe YouTube Music search types into the
//! Piped-Backend model types.
//!
//! Every function is pure: it only copies and rescales values, it never
//! touches the network. Fields that rustypipe cannot provide are left at
//! their "unknown" defaults (`-1`, `None`), and albums without a playlist
//! ID are skipped (their URL would not open).

use model::search::{ChannelItem, PlaylistItem};
use model::streams::StreamItem;
use rustypipe::model::{AlbumItem, ArtistId, ArtistItem, MusicPlaylistItem, TrackItem};

use crate::convert::best_thumbnail;

/// The uploader of a music item, from its first artist: the name, and a
/// channel URL when rustypipe gave an artist ID.
fn first_artist(artists: &[ArtistId]) -> (Option<String>, Option<String>) {
    match artists.first() {
        Some(artist) => (
            Some(artist.name.clone()),
            artist.id.as_deref().map(|id| format!("/channel/{id}")),
        ),
        None => (None, None),
    }
}

/// Converts a rustypipe [`TrackItem`] into a Piped stream item. The first
/// artist becomes the uploader; songs never report a view count, videos do
/// when YouTube gives one.
pub fn track_item_to_stream_item(item: &TrackItem, is_song: bool) -> StreamItem {
    let (uploader_name, uploader_url) = first_artist(&item.artists);
    StreamItem {
        url: Some(format!("/watch?v={}", item.id)),
        r#type: Some("stream".to_owned()),
        title: Some(item.name.clone()),
        thumbnail: best_thumbnail(&item.cover),
        uploader_name,
        uploader_url,
        uploader_avatar: None,
        uploaded_date: None,
        short_description: None,
        duration: item.duration.map_or(-1, |seconds| seconds as i64),
        views: if is_song {
            -1
        } else {
            item.view_count.map_or(-1, |count| count as i64)
        },
        uploaded: -1,
        uploader_verified: false,
        is_short: false,
        is_live: false,
        access: model::streams::ItemAccess::Open,
    }
}

/// Converts a rustypipe [`AlbumItem`] into a Piped playlist item, `None`
/// when rustypipe gave no playlist ID (the URL would not open).
pub fn album_item_to_playlist_item(item: &AlbumItem) -> Option<PlaylistItem> {
    let playlist_id = item.playlist_id.clone()?;
    let (uploader_name, uploader_url) = first_artist(&item.artists);
    Some(PlaylistItem {
        url: format!("/playlist?list={}", playlist_id),
        r#type: "playlist".to_owned(),
        name: Some(item.name.clone()),
        thumbnail: best_thumbnail(&item.cover).unwrap_or_default(),
        uploader_name,
        uploader_url,
        uploader_verified: false,
        playlist_type: Some(playlist_type(&playlist_id)),
        videos: -1,
    })
}

/// Converts a rustypipe [`MusicPlaylistItem`] into a Piped playlist item;
/// without a channel the uploader stays `null`.
pub fn music_playlist_item_to_playlist_item(item: &MusicPlaylistItem) -> PlaylistItem {
    PlaylistItem {
        url: format!("/playlist?list={}", item.id),
        r#type: "playlist".to_owned(),
        name: Some(item.name.clone()),
        thumbnail: best_thumbnail(&item.thumbnail).unwrap_or_default(),
        uploader_name: item.channel.as_ref().map(|channel| channel.name.clone()),
        uploader_url: item
            .channel
            .as_ref()
            .map(|channel| format!("/channel/{}", channel.id)),
        uploader_verified: false,
        playlist_type: Some(playlist_type(&item.id)),
        videos: item.track_count.map_or(-1, |count| count as i64),
    }
}

/// Converts a rustypipe [`ArtistItem`] into a Piped channel item.
pub fn artist_item_to_channel_item(item: &ArtistItem) -> ChannelItem {
    ChannelItem {
        url: format!("/channel/{}", item.id),
        r#type: "channel".to_owned(),
        name: Some(item.name.clone()),
        thumbnail: best_thumbnail(&item.avatar).unwrap_or_default(),
        description: None,
        subscribers: item.subscriber_count.map_or(-1, |count| count as i64),
        videos: -1,
        verified: true,
    }
}

/// The Piped playlist type: mix streams for auto-generated "RD" playlists.
fn playlist_type(id: &str) -> String {
    if id.starts_with("RD") {
        "MIX_STREAM".to_owned()
    } else {
        "NORMAL".to_owned()
    }
}

#[cfg(test)]
#[path = "music_search_tests.rs"]
mod tests;
