//! The trait every content source implements.
//!
//! A `Source` turns service-specific identifiers into source-agnostic values
//! ([`model::source::Item`], [`model::source::LiveStatus`],
//! [`model::source::Playback`]) so feeds and the web UI stay agnostic of
//! whether the content is YouTube or Twitch. Methods use the same
//! `impl Future<Output = ...> + Send` style as `extractor::Extractor` (no
//! async-trait).

use std::future::Future;

use model::source::{ChannelMeta, ChannelRef, Item, LiveStatus, Playback, Service};

use crate::error::SourceError;

/// A source of channel display data (lib-3): the Twitch source answers it in
/// one batched request per 100 channels.
pub trait ChannelMetaSource {
    /// The display data of `channels`, in the same order; unknown channels
    /// are left out.
    fn channel_meta(
        &self,
        channels: &[ChannelRef],
    ) -> impl Future<Output = Result<Vec<ChannelMeta>, SourceError>> + Send;
}

/// A source of VOD listing data (lib-5): the Twitch source looks a VOD up
/// by id.
pub trait VodInfoSource {
    /// The listing data of the VOD `vod_id`.
    fn vod_info(
        &self,
        vod_id: &str,
    ) -> impl Future<Output = Result<crate::VodItem, SourceError>> + Send;
}

/// A source of a channel's recent saved broadcasts (twitch-feed-1): the
/// Twitch source answers with one request.
pub trait VodListSource {
    /// The newest saved broadcasts of the channel `login`, newest first.
    fn recent_vods(
        &self,
        login: &str,
    ) -> impl Future<Output = Result<Vec<crate::VodItem>, SourceError>> + Send;
}

/// A source of items (videos, live streams, VODs and clips) from one service.
pub trait Source {
    /// The service this source serves (e.g. [`Service::YouTube`]).
    fn service(&self) -> Service;

    /// Resolves `input` (a channel id, a `/channel/` URL or a `@handle`) to a
    /// [`ChannelRef`]. Returns [`SourceError::NotFound`] when `input` cannot be
    /// resolved by this source.
    fn resolve_channel(
        &self,
        input: &str,
    ) -> impl Future<Output = Result<ChannelRef, SourceError>> + Send;

    /// Fetches the first page of the channel's items.
    fn channel_items(
        &self,
        channel: &ChannelRef,
    ) -> impl Future<Output = Result<Vec<Item>, SourceError>> + Send;

    /// Reports whether each channel is live right now, derived from the
    /// channel's first page of items (no extra fetches beyond that).
    fn live_status(
        &self,
        channels: &[ChannelRef],
    ) -> impl Future<Output = Result<Vec<LiveStatus>, SourceError>> + Send;

    /// Returns where to fetch the media for `item`.
    fn playback(&self, item: &Item) -> impl Future<Output = Result<Playback, SourceError>> + Send;
}
