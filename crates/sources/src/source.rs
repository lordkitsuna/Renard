//! The trait every content source implements.
//!
//! A `Source` turns service-specific identifiers into source-agnostic values
//! ([`model::source::Item`], [`model::source::LiveStatus`],
//! [`model::source::Playback`]) so feeds and the web UI stay agnostic of
//! whether the content is YouTube or Twitch. Methods use the same
//! `impl Future<Output = ...> + Send` style as `extractor::Extractor` (no
//! async-trait).

use std::future::Future;

use model::source::{ChannelRef, Item, LiveStatus, Playback, Service};

use crate::error::SourceError;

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
