//! The trait every video source implements.

use std::future::Future;

use model::channel::{Channel, ChannelTabPage, StreamsPage};
use model::comments::CommentsPage;
use model::credentials::Credentials;
use model::music_search::MusicSearchKind;
use model::playlist::Playlist;
use model::search::{SearchFilter, SearchResult};
use model::streams::Streams;
use model::video_id::VideoId;

use crate::extract_error::ExtractError;
use crate::rusty_pipe_extractor::SabrPlayerClient;

/// A source of stream metadata for YouTube videos.
pub trait Extractor {
    /// Fetches the `GET /streams/{videoId}` payload for `video_id`.
    fn streams(
        &self,
        video_id: &VideoId,
    ) -> impl Future<Output = Result<Streams, ExtractError>> + Send;

    /// Fetches a FRESH, uncached `streams` payload for `video_id`. Caching
    /// layers keep the payload's `serde(skip)` fields (the SABR inputs) out
    /// of the cache, so a cache hit never carries them; callers that need
    /// those fields (the SABR serving layer) use this instead of
    /// [`Extractor::streams`]. The default goes straight to `streams`, so
    /// only caching wrappers need to override it.
    fn streams_fresh(
        &self,
        video_id: &VideoId,
    ) -> impl Future<Output = Result<Streams, ExtractError>> + Send {
        self.streams(video_id)
    }

    /// [`Extractor::channel_tab`] straight from upstream (lib-6: the YouTube
    /// live check must see a stream end within minutes, not after the
    /// cache's 30). The default goes straight to `channel_tab`, so only
    /// caching wrappers need to override it.
    fn channel_tab_fresh(
        &self,
        data: &str,
        nextpage: Option<&str>,
    ) -> impl Future<Output = Result<ChannelTabPage, ExtractError>> + Send {
        self.channel_tab(data, nextpage)
    }

    /// Fetches the `streams` payload for `video_id` AS the user whose
    /// `credentials` these are (yt-auth-1). Never served from, or written
    /// to, any cache shared between users. The default refuses with
    /// [`ExtractError::CredentialsUnsupported`] instead of quietly fetching
    /// anonymously, so a wrapper that forgets to forward this is caught.
    fn streams_with_credentials(
        &self,
        video_id: &VideoId,
        credentials: &Credentials,
    ) -> impl Future<Output = Result<Streams, ExtractError>> + Send {
        let _ = (video_id, credentials);
        async { Err(ExtractError::CredentialsUnsupported) }
    }

    /// Sends one playback report AS the user whose `credentials` these
    /// are (yt-watch-reports): `url` is a [`model::streams::WatchReportUrls`]
    /// URL with the report's parameters added. The default refuses with
    /// [`ExtractError::CredentialsUnsupported`].
    fn send_watch_report(
        &self,
        url: &str,
        video_id: &VideoId,
        credentials: &Credentials,
    ) -> impl Future<Output = Result<(), ExtractError>> + Send {
        let _ = (url, video_id, credentials);
        async { Err(ExtractError::CredentialsUnsupported) }
    }

    /// Fetches the first page of the video's comments.
    fn comments(
        &self,
        video_id: &VideoId,
    ) -> impl Future<Output = Result<CommentsPage, ExtractError>> + Send;

    /// Fetches the next comments page encoded in `nextpage` (also used for
    /// a comment's replies).
    fn comments_next(
        &self,
        video_id: &VideoId,
        nextpage: &str,
    ) -> impl Future<Output = Result<CommentsPage, ExtractError>> + Send;

    /// Searches YouTube with `query`, restricted to the item types in `filter`.
    fn search(
        &self,
        query: &str,
        filter: SearchFilter,
    ) -> impl Future<Output = Result<SearchResult, ExtractError>> + Send;

    /// Fetches the next search page encoded in `nextpage`.
    fn search_next(
        &self,
        nextpage: &str,
    ) -> impl Future<Output = Result<SearchResult, ExtractError>> + Send;

    /// Searches YouTube Music with `query`, restricted to `kind`.
    fn music_search(
        &self,
        query: &str,
        kind: MusicSearchKind,
    ) -> impl Future<Output = Result<SearchResult, ExtractError>> + Send;

    /// Fetches the next music search page encoded in `nextpage`.
    fn music_search_next(
        &self,
        nextpage: &str,
    ) -> impl Future<Output = Result<SearchResult, ExtractError>> + Send;

    /// Returns YouTube search suggestions for the partial `query`.
    fn suggestions(
        &self,
        query: &str,
    ) -> impl Future<Output = Result<Vec<String>, ExtractError>> + Send;

    /// Fetches the channel with ID `id` (its Videos tab and metadata).
    fn channel(&self, id: &str) -> impl Future<Output = Result<Channel, ExtractError>> + Send;

    /// Fetches the channel by its name or `@handle`.
    fn channel_by_name(
        &self,
        name: &str,
    ) -> impl Future<Output = Result<Channel, ExtractError>> + Send;

    /// Fetches the channel's next Videos page encoded in `nextpage`.
    fn channel_next(
        &self,
        id: &str,
        nextpage: &str,
    ) -> impl Future<Output = Result<StreamsPage, ExtractError>> + Send;

    /// Fetches a page of the channel tab whose data is in `data`.
    fn channel_tab(
        &self,
        data: &str,
        nextpage: Option<&str>,
    ) -> impl Future<Output = Result<ChannelTabPage, ExtractError>> + Send;

    /// Fetches the playlist with ID `id`.
    fn playlist(&self, id: &str) -> impl Future<Output = Result<Playlist, ExtractError>> + Send;

    /// Fetches the playlist's next page encoded in `nextpage`.
    fn playlist_next(
        &self,
        id: &str,
        nextpage: &str,
    ) -> impl Future<Output = Result<StreamsPage, ExtractError>> + Send;

    /// Resolves a YouTube clip id (`youtube.com/clip/<id>`) to the id of
    /// the clipped video (`GET /clips/{id}`). The default answers
    /// [`ExtractError::NotFound`] (test doubles need no clips).
    fn resolve_clip(
        &self,
        clip_id: &str,
    ) -> impl Future<Output = Result<VideoId, ExtractError>> + Send {
        let _ = clip_id;
        async { Err(ExtractError::NotFound) }
    }

    /// A newly minted (never cached) content PO token for `video_id`, for
    /// a SABR session YouTube asked to re-attest mid-stream (web-1).
    /// `None` without botguard or when minting fails; the default is
    /// `None` (test doubles and plain extractors have no minter).
    fn fresh_po_token(
        &self,
        video_id: &VideoId,
    ) -> impl Future<Output = Option<model::streams::PoToken>> + Send {
        let _ = video_id;
        async { None }
    }

    /// web-4: true while web-client SABR sessions are known to be
    /// refused after about a minute: an attestor is configured but holds
    /// no fresh attested visitor. The DASH route then serves plain links
    /// where they exist. Extractors without an attestor: false.
    fn sabr_untrusted(&self) -> bool {
        false
    }

    /// skip-seed-1: true while this server's own guest requests are known
    /// to meet YouTube's bot check (the attestor's hour-long pause after
    /// one did). A signed-in caller then skips optional guest fetches,
    /// which would only fail. Extractors without an attestor: false.
    fn guest_flagged(&self) -> bool {
        false
    }

    /// decisions-f: a guest wants web-client SABR now (a guest SABR
    /// manifest or open). The attestor refreshes its visitor only while
    /// such uses are recent, and starts at once after an idle spell.
    /// Extractors without an attestor: nothing.
    fn note_guest_sabr(&self) {}

    /// The Innertube client whose player response feeds SABR sessions:
    /// the SABR session identity must name the same client, or YouTube
    /// refuses the stream. The default is the IOS client (what an
    /// extractor without botguard uses).
    fn sabr_player_client(&self) -> SabrPlayerClient {
        SabrPlayerClient::Ios
    }

    /// sabr-web-3: the version of `client` that player requests send
    /// right now (YouTube's live one), when the extractor knows it. A
    /// SABR session names it instead of the hard-coded fallback.
    fn live_client_version(&self, client: SabrPlayerClient) -> Option<String> {
        let _ = client;
        None
    }
}
