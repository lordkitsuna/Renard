//! Blanket [`Extractor`] impl for [`Arc`] so one extractor instance (same
//! caches and rate limiting) can be shared between the app router and
//! background tasks.

use std::future::Future;
use std::sync::Arc;

use model::channel::{Channel, ChannelTabPage, StreamsPage};
use model::comments::CommentsPage;
use model::credentials::Credentials;
use model::music_search::MusicSearchKind;
use model::playlist::Playlist;
use model::search::{SearchFilter, SearchResult};
use model::streams::Streams;
use model::video_id::VideoId;

use crate::extract_error::ExtractError;
use crate::extractor::Extractor;
use crate::rusty_pipe_extractor::SabrPlayerClient;

impl<E: Extractor + Send + Sync + 'static> Extractor for Arc<E> {
    /// Fetches the `GET /streams/{videoId}` payload for `video_id`.
    fn streams(
        &self,
        video_id: &VideoId,
    ) -> impl Future<Output = Result<Streams, ExtractError>> + Send {
        (**self).streams(video_id)
    }

    /// Delegates so the fresh-SABR override is not lost behind an `Arc`
    /// (the trait default would route back through `streams`).
    fn channel_tab_fresh(
        &self,
        data: &str,
        nextpage: Option<&str>,
    ) -> impl Future<Output = Result<ChannelTabPage, ExtractError>> + Send {
        (**self).channel_tab_fresh(data, nextpage)
    }

    fn streams_fresh(
        &self,
        video_id: &VideoId,
    ) -> impl Future<Output = Result<Streams, ExtractError>> + Send {
        (**self).streams_fresh(video_id)
    }

    /// Delegates: the trait default would refuse.
    fn streams_with_credentials(
        &self,
        video_id: &VideoId,
        credentials: &Credentials,
    ) -> impl Future<Output = Result<Streams, ExtractError>> + Send {
        (**self).streams_with_credentials(video_id, credentials)
    }

    /// Delegates: the trait default would refuse.
    fn send_watch_report(
        &self,
        url: &str,
        video_id: &VideoId,
        credentials: &Credentials,
    ) -> impl Future<Output = Result<(), ExtractError>> + Send {
        (**self).send_watch_report(url, video_id, credentials)
    }

    /// Fetches the first page of the video's comments.
    fn comments(
        &self,
        video_id: &VideoId,
    ) -> impl Future<Output = Result<CommentsPage, ExtractError>> + Send {
        (**self).comments(video_id)
    }

    /// Fetches the next comments page encoded in `nextpage` (also used for
    /// a comment's replies).
    fn comments_next(
        &self,
        video_id: &VideoId,
        nextpage: &str,
    ) -> impl Future<Output = Result<CommentsPage, ExtractError>> + Send {
        (**self).comments_next(video_id, nextpage)
    }

    /// Searches YouTube with `query`, restricted to the item types in `filter`.
    fn search(
        &self,
        query: &str,
        filter: SearchFilter,
    ) -> impl Future<Output = Result<SearchResult, ExtractError>> + Send {
        (**self).search(query, filter)
    }

    /// Fetches the next search page encoded in `nextpage`.
    fn search_next(
        &self,
        nextpage: &str,
    ) -> impl Future<Output = Result<SearchResult, ExtractError>> + Send {
        (**self).search_next(nextpage)
    }

    /// Searches YouTube Music with `query`, restricted to `kind`.
    fn music_search(
        &self,
        query: &str,
        kind: MusicSearchKind,
    ) -> impl Future<Output = Result<SearchResult, ExtractError>> + Send {
        (**self).music_search(query, kind)
    }

    /// Fetches the next music search page encoded in `nextpage`.
    fn music_search_next(
        &self,
        nextpage: &str,
    ) -> impl Future<Output = Result<SearchResult, ExtractError>> + Send {
        (**self).music_search_next(nextpage)
    }

    /// Returns YouTube search suggestions for the partial `query`.
    fn suggestions(
        &self,
        query: &str,
    ) -> impl Future<Output = Result<Vec<String>, ExtractError>> + Send {
        (**self).suggestions(query)
    }

    /// Fetches the channel with ID `id` (its Videos tab and metadata).
    fn channel(&self, id: &str) -> impl Future<Output = Result<Channel, ExtractError>> + Send {
        (**self).channel(id)
    }

    /// Fetches the channel by its name or `@handle`.
    fn channel_by_name(
        &self,
        name: &str,
    ) -> impl Future<Output = Result<Channel, ExtractError>> + Send {
        (**self).channel_by_name(name)
    }

    /// Fetches the channel's next Videos page encoded in `nextpage`.
    fn channel_next(
        &self,
        id: &str,
        nextpage: &str,
    ) -> impl Future<Output = Result<StreamsPage, ExtractError>> + Send {
        (**self).channel_next(id, nextpage)
    }

    /// Fetches a page of the channel tab whose data is in `data`.
    fn channel_tab(
        &self,
        data: &str,
        nextpage: Option<&str>,
    ) -> impl Future<Output = Result<ChannelTabPage, ExtractError>> + Send {
        (**self).channel_tab(data, nextpage)
    }

    /// Fetches the playlist with ID `id`.
    fn playlist(&self, id: &str) -> impl Future<Output = Result<Playlist, ExtractError>> + Send {
        (**self).playlist(id)
    }

    /// Fetches the playlist's next page encoded in `nextpage`.
    fn playlist_next(
        &self,
        id: &str,
        nextpage: &str,
    ) -> impl Future<Output = Result<StreamsPage, ExtractError>> + Send {
        (**self).playlist_next(id, nextpage)
    }

    /// Delegates: the trait default would answer `NotFound`.
    fn resolve_clip(
        &self,
        clip_id: &str,
    ) -> impl Future<Output = Result<VideoId, ExtractError>> + Send {
        (**self).resolve_clip(clip_id)
    }

    fn sabr_player_client(&self) -> SabrPlayerClient {
        (**self).sabr_player_client()
    }

    fn live_client_version(&self, client: SabrPlayerClient) -> Option<String> {
        (**self).live_client_version(client)
    }

    fn fresh_po_token(
        &self,
        video_id: &VideoId,
    ) -> impl Future<Output = Option<model::streams::PoToken>> + Send {
        (**self).fresh_po_token(video_id)
    }

    fn sabr_untrusted(&self) -> bool {
        (**self).sabr_untrusted()
    }

    fn guest_flagged(&self) -> bool {
        (**self).guest_flagged()
    }

    fn note_guest_sabr(&self) {
        (**self).note_guest_sabr();
    }
}

#[cfg(test)]
#[path = "shared_arc_tests.rs"]
mod tests;
