//! The YouTube implementation of [`Source`](crate::Source).
//!
//! Wraps a shared [`Extractor`]; no fetching logic is duplicated here —
//! channel items come from the extractor's channel page, live status is
//! derived from those items, and playback reuses the same DASH path the
//! watch page uses for VODs (the extractor's HLS manifest URL for live).

use std::sync::Arc;

use extractor::Extractor;
use model::search::ContentItem;
use model::source::{ChannelRef, Item, ItemKind, LiveStatus, Playback, PlaybackFormat, Service};
use model::streams::StreamItem;
use model::video_id::VideoId;

use crate::error::SourceError;
use crate::source::Source;

/// A [`Source`] for YouTube, wrapping a shared [`Extractor`].
pub struct YouTubeSource<E: Extractor> {
    extractor: Arc<E>,
}

impl<E: Extractor> YouTubeSource<E> {
    /// Wraps `extractor` as a source.
    pub fn new(extractor: E) -> Self {
        Self {
            extractor: Arc::new(extractor),
        }
    }
}

impl<E: Extractor + Send + Sync + 'static> Source for YouTubeSource<E> {
    fn service(&self) -> Service {
        Service::YouTube
    }

    /// Resolves `input` to a channel id.
    ///
    /// Accepts a raw channel id (e.g. `UC...`) or a `/channel/{id}` path with
    /// or without a `https://www.youtube.com` prefix. Handles (`@handle`) are
    /// not resolvable by this source yet (no handle → id lookup), so they
    /// return [`SourceError::NotFound`].
    async fn resolve_channel(&self, input: &str) -> Result<ChannelRef, SourceError> {
        parse_channel(input)
    }

    /// Fetches the channel page and maps its first page of stream items to
    /// [`Item`]s (live items by URL, the rest as videos).
    async fn channel_items(&self, channel: &ChannelRef) -> Result<Vec<Item>, SourceError> {
        let page = self
            .extractor
            .channel(&channel.id)
            .await
            .map_err(SourceError::from)?;
        Ok(page
            .related_streams
            .iter()
            .filter_map(|item| match item {
                ContentItem::Stream(stream) => Some(stream_to_item(stream, channel)),
                _ => None,
            })
            .collect())
    }

    /// Reports each channel's live status, derived from its first page of
    /// items (the same single fetch [`channel_items`](Self::channel_items)
    /// does; no extra fetches).
    async fn live_status(&self, channels: &[ChannelRef]) -> Result<Vec<LiveStatus>, SourceError> {
        let mut statuses = Vec::with_capacity(channels.len());
        for channel in channels {
            let items = self.channel_items(channel).await?;
            let live = items.into_iter().find(|item| item.kind == ItemKind::Live);
            statuses.push(match live {
                Some(item) => LiveStatus {
                    channel_id: channel.id.clone(),
                    live: true,
                    title: item.title,
                    viewers: item.viewers,
                    started_ms: item.live_since_ms,
                    ..Default::default()
                },
                None => LiveStatus {
                    channel_id: channel.id.clone(),
                    live: false,
                    title: None,
                    viewers: None,
                    started_ms: None,
                    ..Default::default()
                },
            });
        }
        Ok(statuses)
    }

    /// VODs use the watch page's DASH path (`/x/dash/{id}.mpd`); live items
    /// use the extractor's HLS manifest URL (fetched via the streams endpoint
    /// like the watch page does).
    async fn playback(&self, item: &Item) -> Result<Playback, SourceError> {
        if item.kind == ItemKind::Live {
            let video_id = VideoId::try_new(&item.id).map_err(|_| SourceError::Unavailable {
                reason: format!("item has an invalid video id: {}", item.id),
            })?;
            let streams = self
                .extractor
                .streams(&video_id)
                .await
                .map_err(SourceError::from)?;
            match streams.hls {
                Some(url) if !url.is_empty() => Ok(Playback {
                    manifest_url: url,
                    is_live: true,
                    format: PlaybackFormat::Hls,
                }),
                _ => Err(SourceError::Unavailable {
                    reason: "no HLS manifest for the live item".to_owned(),
                }),
            }
        } else {
            Ok(Playback {
                manifest_url: format!("/x/dash/{}.mpd", item.id),
                is_live: false,
                format: PlaybackFormat::Dash,
            })
        }
    }
}

/// Parses `input` (a channel id, a `/channel/` URL or a `@handle`) into a
/// [`ChannelRef`], or [`SourceError::NotFound`] when it is not resolvable.
fn parse_channel(input: &str) -> Result<ChannelRef, SourceError> {
    let input = input.trim();
    if input.starts_with('@') {
        // No handle → id lookup in this source yet.
        return Err(SourceError::NotFound);
    }
    let raw = input
        .strip_prefix("/channel/")
        .or_else(|| input.strip_prefix("https://www.youtube.com/channel/"))
        .unwrap_or(input);
    if !raw.bytes().all(is_channel_id_byte) {
        return Err(SourceError::NotFound);
    }
    let id = raw.trim_end_matches('/');
    if id.is_empty() {
        return Err(SourceError::NotFound);
    }
    Ok(ChannelRef {
        service: Service::YouTube,
        id: id.to_owned(),
        login_or_handle: None,
        name: None,
    })
}

fn is_channel_id_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_'
}

/// Maps a related-stream item to an [`Item`] of the given channel.
fn stream_to_item(stream: &StreamItem, channel: &ChannelRef) -> Item {
    let (id, kind) = stream.url.as_deref().map(video_ref).unwrap_or_default();
    Item {
        service: channel.service,
        id,
        kind,
        title: stream.title.clone(),
        channel_id: channel.id.clone(),
        channel_name: stream
            .uploader_name
            .clone()
            .or_else(|| channel.name.clone()),
        thumbnail: stream.thumbnail.clone(),
        published_ms: (stream.uploaded > 0).then_some(stream.uploaded),
        duration_secs: (stream.duration > 0).then_some(stream.duration),
        live_since_ms: None,
        viewers: None,
    }
}

/// The video id and kind for a related-stream URL
/// (`/watch?v=...`, `/live/...` or `/shorts/...`).
fn video_ref(url: &str) -> (String, ItemKind) {
    if let Some(rest) = url.strip_prefix("/watch?v=") {
        (
            rest.split('&').next().unwrap_or_default().to_owned(),
            ItemKind::Video,
        )
    } else if let Some(rest) = url.strip_prefix("/live/") {
        (rest.to_owned(), ItemKind::Live)
    } else if let Some(rest) = url.strip_prefix("/shorts/") {
        (rest.to_owned(), ItemKind::Video)
    } else {
        (String::new(), ItemKind::Video)
    }
}
