//! Converts rustypipe playlist data into Piped playlist JSON.

use model::channel::StreamsPage;
use model::playlist::Playlist;
use rustypipe::model::paginator::Paginator;
use rustypipe::model::richtext::ToPlaintext;
use rustypipe::model::{Playlist as RustyPlaylist, VideoItem};

use crate::convert::best_thumbnail;
use crate::search_convert::{encode_next, video_item_to_content_item};

/// Converts a rustypipe [`RustyPlaylist`] (fetched via `playlist`) into a
/// Piped [`Playlist`].
pub fn playlist(playlist: &RustyPlaylist) -> Playlist {
    let (uploader, uploader_url) = match &playlist.channel {
        Some(channel) => (
            uploader_name(channel),
            Some(format!("/channel/{}", channel.id)),
        ),
        None => (None, None),
    };
    Playlist {
        name: Some(playlist.name.clone()),
        thumbnail_url: best_thumbnail(&playlist.thumbnail),
        description: playlist
            .description
            .as_ref()
            .map(|description| description.to_plaintext()),
        banner_url: None,
        nextpage: encode_next(&playlist.videos, None, playlist.visitor_data.as_deref()),
        uploader,
        uploader_url,
        uploader_avatar: None,
        videos: playlist.video_count as i32,
        related_streams: playlist
            .videos
            .items
            .iter()
            .map(video_item_to_content_item)
            .collect(),
    }
}

/// The uploader name of the channel owning the playlist, `None` when the
/// channel is absent or its name is empty.
fn uploader_name(channel: &rustypipe::model::ChannelId) -> Option<String> {
    if channel.name.is_empty() {
        None
    } else {
        Some(channel.name.clone())
    }
}

/// Converts a page of a playlist's videos into a Piped streams page.
pub fn playlist_page(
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

#[cfg(test)]
mod tests;
