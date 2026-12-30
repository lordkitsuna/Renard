//! [`Extractor`] implementation backed by the rustypipe crate.

use std::path::Path;
use std::sync::Arc;

use model::channel::{Channel, ChannelTabPage, StreamsPage};
use model::comments::CommentsPage;
use model::credentials::Credentials;
use model::music_search::MusicSearchKind;
use model::playlist::Playlist;
use model::search::{SearchFilter, SearchResult};
use model::streams::Streams;
use model::video_id::VideoId;
use rustypipe::client::{RustyPipe, UserAuthCookie};
use rustypipe::error::{Error, ExtractionError};
use rustypipe::model::{PlaylistItem, UrlTarget, VideoItem, YouTubeItem};
use rustypipe::param::ChannelVideoTab;
use rustypipe::param::search_filter::{Feature, ItemType, SearchFilter as RustySearchFilter};
use tokio::try_join;

use crate::channel_convert;
use crate::comments_convert;
use crate::convert;
use crate::extract_error::{ExtractError, map_error, map_resolve_error};
use crate::extractor::Extractor;
use crate::playlist_convert;
use crate::search_convert;

/// An [`Extractor`] that queries YouTube through rustypipe.
pub struct RustyPipeExtractor {
    client: RustyPipe,
    /// The botguard sidecar, when `[youtube.botguard] bin` enabled one.
    botguard: Option<crate::botguard::BotguardClient>,
    /// The client the SABR player response is fetched with (only
    /// meaningful with botguard; `Ios` is what plain extraction uses).
    sabr_player_client: SabrPlayerClient,
    /// Signed-in cookies with resolved session headers (botguard only).
    resolved_cookies: crate::resolved_cookies::ResolvedCookies<UserAuthCookie>,
    /// The visitor attestor (web-2), when `[youtube.attestor]` enabled one.
    attestor: Option<crate::attestor::Attestor>,
    /// The live client versions from rustypipe's cache (sabr-web-3).
    client_versions: crate::client_versions::ClientVersions,
    /// The first comments-page tokens of recently fetched video details.
    comment_tokens: crate::comment_tokens::CommentTokens,
}

/// The player clients of the plain `/streams` path, in order: the same
/// list rustypipe uses without botguard. Kept explicit because rustypipe
/// moves `Desktop` to the front when botguard is configured, and the
/// desktop client needs player-JS deobfuscation, which the patched
/// deobfuscator can no longer do (yt-sabr-4b, 2026-12-06: "could not
/// extract sig fn name"); a deobfuscation error does not fall through to
/// the next client, so botguard would otherwise break every `/streams`.
///
/// Tried after [`PREFERRED_PLAIN_PLAYER_CLIENTS`] fails.
const PLAIN_PLAYER_CLIENTS: &[rustypipe::client::ClientType] = &[
    rustypipe::client::ClientType::Ios,
    rustypipe::client::ClientType::Tv,
];

/// Tried first for plain stream URLs (fix-2, 2026-12-21): YouTube serves
/// IOS stream URLs for only about the first minute without a PO token
/// (later byte ranges answer 403, so seeking and long playback die), while
/// the VISIONOS client's URLs serve the whole file without one. Some
/// videos come back unusable from VISIONOS (e.g. audio formats without a
/// size, seen on an hour-long video), and rustypipe does not move on to
/// the next client after such an answer, so any failure here falls back
/// to [`PLAIN_PLAYER_CLIENTS`] in a separate call.
const PREFERRED_PLAIN_PLAYER_CLIENTS: &[rustypipe::client::ClientType] =
    &[rustypipe::client::ClientType::VisionOs];

/// The clients of the SABR path without botguard: the response must come
/// from the IOS client, because that is the identity the SABR session
/// presents ([`sabr_client_identity`] of [`SabrPlayerClient::Ios`]).
const SABR_PLAIN_PLAYER_CLIENTS: &[rustypipe::client::ClientType] = &[
    rustypipe::client::ClientType::Ios,
    rustypipe::client::ClientType::Tv,
];

/// The client of a signed-in fetch (yt-auth-4): always the desktop web
/// client. Login cookies only authenticate browser clients (rustypipe sends
/// no credential with IOS; TV would need an OAuth token), and the live
/// sign-in check (2026-12-08, `server/tests/live_signin.rs`) showed that
/// YouTube keeps the age wall for a signed-in MWEB request while the same
/// cookies unlock the video through WEB. The SABR layer presents the
/// identity of the client that produced the response, so both sides use
/// this one rule, whatever client anonymous fetches are configured with.
pub const fn signed_in_player_client() -> SabrPlayerClient {
    SabrPlayerClient::Desktop
}

/// Maps a signed-in fetch's error. A login rejection is the user's own
/// credential problem: it becomes [`ExtractError::CredentialsRejected`],
/// which the rate limiter does NOT count as throttling (rustypipe's
/// `NoLogin` otherwise trips the shared circuit breaker, so one user's
/// stale cookie would block everyone).
fn map_credentialed_error(error: Error) -> ExtractError {
    match error {
        Error::Auth(_) => ExtractError::CredentialsRejected,
        other => map_error(other),
    }
}

/// Which Innertube client produces the SABR player response (yt-sabr-4a).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SabrPlayerClient {
    /// The IOS client — what extraction used before botguard existed;
    /// used whenever botguard is off.
    Ios,
    /// The mobile web client (MWEB, `clientName` 2), like PipePipe.
    Mweb,
    /// The desktop web client (WEB, `clientName` 1).
    Desktop,
}

impl SabrPlayerClient {
    /// Parses the `[proxy.sabr] player_client` value. Only the
    /// web-family names are configurable; `Ios` is the internal default
    /// while botguard is off.
    pub fn from_config(value: &str) -> Result<Self, String> {
        match value.trim().to_ascii_lowercase().as_str() {
            "mweb" => Ok(Self::Mweb),
            "desktop" => Ok(Self::Desktop),
            other => Err(format!(
                "player_client must be one of mweb, desktop, got {other:?}"
            )),
        }
    }

    /// The rustypipe client type this maps to.
    #[must_use]
    pub fn client_type(self) -> rustypipe::client::ClientType {
        match self {
            Self::Ios => rustypipe::client::ClientType::Ios,
            Self::Mweb => rustypipe::client::ClientType::Mobile,
            Self::Desktop => rustypipe::client::ClientType::Desktop,
        }
    }
}

impl std::fmt::Display for SabrPlayerClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let name = match self {
            Self::Ios => "ios",
            Self::Mweb => "mweb",
            Self::Desktop => "desktop",
        };
        f.write_str(name)
    }
}

impl RustyPipeExtractor {
    /// Creates an extractor with a rustypipe client that caches its data
    /// in `storage_dir`. Botguard is EXPLICITLY off: rustypipe would
    /// otherwise auto-detect a `rustypipe-botguard` binary next to the
    /// server and silently change the client order.
    pub fn new(storage_dir: &Path) -> Result<Self, ExtractError> {
        let client_versions = crate::client_versions::ClientVersions::default();
        let client = RustyPipe::builder()
            .storage_dir(storage_dir)
            .storage(client_versions.storage(storage_dir))
            .no_botguard()
            .build()
            .map_err(|source| ExtractError::Upstream(Arc::new(source)))?;
        Ok(Self {
            client,
            botguard: None,
            sabr_player_client: SabrPlayerClient::Ios,
            resolved_cookies: crate::resolved_cookies::ResolvedCookies::new(),
            attestor: None,
            client_versions,
            comment_tokens: crate::comment_tokens::CommentTokens::default(),
        })
    }

    /// Uses `attestor`'s attested visitor data for the SABR player request
    /// (web-2): without it YouTube refuses web-client SABR streams after
    /// about a minute. Only meaningful with botguard.
    #[must_use]
    pub fn with_attestor(mut self, attestor: crate::attestor::Attestor) -> Self {
        self.attestor = Some(attestor);
        self
    }

    /// Creates an extractor with the botguard sidecar enabled: rustypipe
    /// mints PO tokens for its web-family player requests, and the SABR
    /// player response is fetched with `sabr_player_client`.
    ///
    /// A missing or unusable binary fails typed as
    /// [`ExtractError::Botguard`] (rustypipe verifies it at
    /// build time); the caller (server startup) then falls back to the
    /// plain [`RustyPipeExtractor::new`] path, so SABR degrades to
    /// today's behaviour with a warning and no panic.
    pub fn with_botguard(
        storage_dir: &Path,
        config: crate::botguard::BotguardConfig,
        sabr_player_client: SabrPlayerClient,
    ) -> Result<Self, ExtractError> {
        let client_versions = crate::client_versions::ClientVersions::default();
        let client = RustyPipe::builder()
            .storage_dir(storage_dir)
            .storage(client_versions.storage(storage_dir))
            .botguard_bin(config.bin.clone())
            .botguard_snapshot_file(config.snapshot_file.clone())
            .build()
            .map_err(|source| match source {
                Error::Extraction(ExtractionError::Botguard(reason)) => ExtractError::Botguard {
                    reason: reason.into_owned(),
                },
                // rustypipe reports a missing/unusable configured
                // binary as `Other("rustypipe-botguard binary not found")`.
                Error::Other(message) if message.contains("botguard") => ExtractError::Botguard {
                    reason: message.into_owned(),
                },
                other => ExtractError::Upstream(Arc::new(other)),
            })?;
        Ok(Self {
            client,
            botguard: Some(crate::botguard::BotguardClient::new(config)),
            sabr_player_client,
            resolved_cookies: crate::resolved_cookies::ResolvedCookies::new(),
            attestor: None,
            client_versions,
            comment_tokens: crate::comment_tokens::CommentTokens::default(),
        })
    }

    /// The rustypipe cookie for a signed-in fetch. With botguard, rustypipe
    /// mints the player PO token for the cookie's own datasync id, which
    /// only a resolved cookie carries: resolve it (one youtube.com fetch,
    /// which also fails for a logged-out cookie) and reuse it for an hour.
    async fn signed_in_cookie(
        &self,
        credentials: &Credentials,
    ) -> Result<UserAuthCookie, ExtractError> {
        let raw = credentials.expose_cookie();
        let cookie = UserAuthCookie::new(raw).map_err(map_credentialed_error)?;
        if self.botguard.is_none() {
            return Ok(cookie);
        }
        let now = std::time::Instant::now();
        if let Some(resolved) = self.resolved_cookies.get(raw, now) {
            return Ok(resolved);
        }
        let resolved = Box::pin(self.client.user_auth_resolve_cookie(&cookie))
            .await
            .map_err(map_credentialed_error)?;
        self.resolved_cookies.put(raw, resolved.clone(), now);
        Ok(resolved)
    }

    /// A bot check on this server's own requests flags its address: the
    /// attestor pauses (its watch-page loads would only prolong it), said
    /// once per pause.
    fn note_error(&self, error: &ExtractError) {
        if !error.is_bot_check() {
            return;
        }
        let paused = self
            .attestor
            .as_ref()
            .is_some_and(crate::attestor::Attestor::note_bot_check);
        if paused {
            warn(
                "youtube: this address got the \"confirm you're not a bot\" check; \
                 the attestor pauses for an hour",
            );
        }
    }

    /// The botguard sidecar client, when enabled.
    #[must_use]
    pub fn botguard(&self) -> Option<&crate::botguard::BotguardClient> {
        self.botguard.as_ref()
    }

    /// The client the SABR player response comes from.
    #[must_use]
    pub fn sabr_player_client(&self) -> SabrPlayerClient {
        self.sabr_player_client
    }
}

impl RustyPipeExtractor {
    /// Player (from the first of `clients` that answers) and details.
    async fn streams_from_clients(
        &self,
        video_id: &VideoId,
        clients: &[rustypipe::client::ClientType],
    ) -> Result<Streams, ExtractError> {
        let query = self.client.query();
        let (player, details) = Box::pin(async {
            try_join!(
                query.player_from_clients(video_id.as_str(), clients),
                query.video_details(video_id.as_str()),
            )
        })
        .await
        .map_err(map_error)?;
        self.remember_comment_token(video_id, &details).await;
        let mut streams = convert::streams_from_player(&player);
        convert::apply_details(&mut streams, &details);
        Ok(streams)
    }

    /// Keeps the first comments-page token of an anonymous details answer
    /// for [`Extractor::comments`].
    async fn remember_comment_token(
        &self,
        video_id: &VideoId,
        details: &rustypipe::model::VideoDetails,
    ) {
        self.comment_tokens
            .remember(
                video_id.as_str(),
                details.top_comments.ctoken.as_deref(),
                details.visitor_data.as_deref(),
            )
            .await;
    }
}

impl Extractor for RustyPipeExtractor {
    async fn streams(&self, video_id: &VideoId) -> Result<Streams, ExtractError> {
        let query = self.client.query();
        // Both awaited to the end (not `try_join!`): the details do not
        // depend on the player client, so a VISIONOS failure falls back
        // for the player alone instead of fetching the details again.
        let (player, details) = Box::pin(async {
            tokio::join!(
                query.player_from_clients(video_id.as_str(), PREFERRED_PLAIN_PLAYER_CLIENTS),
                query.video_details(video_id.as_str()),
            )
        })
        .await;
        if let Ok(details) = &details {
            self.remember_comment_token(video_id, details).await;
        }
        let error = match (player, details) {
            (Ok(player), Ok(details)) => {
                let mut streams = convert::streams_from_player(&player);
                convert::apply_details(&mut streams, &details);
                return Ok(streams);
            }
            (Err(error), Ok(details)) => {
                let error = map_error(error);
                self.note_error(&error);
                warn_visionos_failed(video_id, &error);
                let fallback =
                    Box::pin(query.player_from_clients(video_id.as_str(), PLAIN_PLAYER_CLIENTS))
                        .await
                        .map_err(map_error);
                return match fallback {
                    Ok(player) => {
                        let mut streams = convert::streams_from_player(&player);
                        convert::apply_details(&mut streams, &details);
                        Ok(streams)
                    }
                    Err(error) => {
                        self.note_error(&error);
                        Err(error)
                    }
                };
            }
            (Err(error), Err(_)) | (Ok(_), Err(error)) => map_error(error),
        };
        // The details failed: both are fetched again, as before.
        self.note_error(&error);
        warn_visionos_failed(video_id, &error);
        let fallback = self
            .streams_from_clients(video_id, PLAIN_PLAYER_CLIENTS)
            .await;
        if let Err(error) = &fallback {
            self.note_error(error);
        }
        fallback
    }

    /// Player and details fetched as the user (rustypipe patch 11: the
    /// cookie rides on this query only and is never cached or stored).
    async fn streams_with_credentials(
        &self,
        video_id: &VideoId,
        credentials: &Credentials,
    ) -> Result<Streams, ExtractError> {
        let cookie = self.signed_in_cookie(credentials).await?;
        let query = self
            .client
            .query()
            .user_auth_cookie(&cookie)
            .authenticated();
        // yt-get-watch: one `get_watch` request, as the browser fetches a
        // video (its watch page never calls `player`; capture 2026-12-27).
        let (player, details) = Box::pin(query.get_watch(video_id.as_str()))
            .await
            .map_err(map_credentialed_error)?;
        let mut streams = convert::streams_from_player(&player);
        convert::apply_details(&mut streams, &details);
        // The answer is SABR-ready (the SABR layer may serve it): with
        // botguard, attach the signed-in session's PO token (bound to the
        // login's datasync ID; a video-bound token leaves the signed-in
        // SABR session "attestation pending").
        if let Some(botguard) = &self.botguard {
            let minted = match cookie.datasync_id() {
                Some(datasync_id) => botguard.session_po_token(&datasync_id).await,
                None => botguard.content_po_token(video_id.as_str()).await,
            };
            match minted {
                Ok(token) => streams.po_token = Some(token),
                Err(error) => botguard.warn_once(&error.to_string()),
            }
        }
        Ok(streams)
    }

    async fn send_watch_report(
        &self,
        url: &str,
        video_id: &VideoId,
        credentials: &Credentials,
    ) -> Result<(), ExtractError> {
        let cookie = self.signed_in_cookie(credentials).await?;
        self.client
            .query()
            .user_auth_cookie(&cookie)
            .authenticated()
            .send_playback_report(url, video_id.as_str())
            .await
            .map_err(map_credentialed_error)
    }

    /// The SABR path (yt-sabr-4a). Without botguard this is exactly the
    /// plain fresh fetch (IOS player response, no token). With botguard
    /// the player response is fetched with the configured web-family
    /// client (which rustypipe fetches with minted PO tokens) and the
    /// content PO token is minted for the video and attached. A botguard
    /// failure is not fatal: the payload simply carries no token, so the
    /// SABR session degrades to the no-token path, warned about once.
    async fn streams_fresh(&self, video_id: &VideoId) -> Result<Streams, ExtractError> {
        let Some(botguard) = &self.botguard else {
            return self
                .streams_from_clients(video_id, SABR_PLAIN_PLAYER_CLIENTS)
                .await;
        };
        let mut query = self.client.query();
        // web-2: an attested visitor makes YouTube trust this session's
        // PO tokens; without one (no attestor, or none fresh) the request
        // goes out as before and SABR falls back to plain links.
        if let Some(visitor_data) = self
            .attestor
            .as_ref()
            .and_then(crate::attestor::Attestor::visitor_data)
        {
            query = query.visitor_data(visitor_data);
        }
        let player = Box::pin(
            query.player_from_client(video_id.as_str(), self.sabr_player_client.client_type()),
        )
        .await
        .map_err(map_error)
        .inspect_err(|error| self.note_error(error))?;
        let mut streams = convert::streams_from_player(&player);
        match botguard.content_po_token(video_id.as_str()).await {
            Ok(token) => streams.po_token = Some(token),
            Err(error) => botguard.warn_once(&error.to_string()),
        }
        Ok(streams)
    }

    async fn comments(&self, video_id: &VideoId) -> Result<CommentsPage, ExtractError> {
        let query = self.client.query();
        // A recent `/streams` fetch kept the first page's token: no second
        // details fetch for it. Should YouTube refuse the kept token, the
        // full fetch below still runs (not when it throttles: that would
        // only add a request).
        if let Some(token) = self.comment_tokens.get(video_id.as_str()).await {
            let kept =
                Box::pin(query.video_comments(&token.ctoken, token.visitor_data.as_deref())).await;
            match kept.map_err(map_error) {
                Ok(paginator) => {
                    let comment_count = paginator.count.map(|count| count as i64).unwrap_or(-1);
                    return Ok(comments_convert::comments_from(&paginator, comment_count));
                }
                Err(ExtractError::Throttled) => return Err(ExtractError::Throttled),
                Err(_) => {}
            }
        }
        let details = Box::pin(query.video_details(video_id.as_str()))
            .await
            .map_err(map_error)?;
        let Some(ctoken) = details.top_comments.ctoken.clone() else {
            return Ok(CommentsPage {
                comments: Vec::new(),
                nextpage: None,
                disabled: true,
                comment_count: 0,
            });
        };
        let paginator = Box::pin(query.video_comments(&ctoken, details.visitor_data.as_deref()))
            .await
            .map_err(map_error)?;
        let comment_count = paginator.count.map(|count| count as i64).unwrap_or(-1);
        Ok(comments_convert::comments_from(&paginator, comment_count))
    }

    async fn comments_next(
        &self,
        _video_id: &VideoId,
        nextpage: &str,
    ) -> Result<CommentsPage, ExtractError> {
        let token = search_convert::decode_next(nextpage)?;
        let query = self.client.query();
        // The visitor the token was issued to, as every other continuation
        // here passes (it used to be dropped for comment pages and replies).
        let visitor_data = token.visitor_data.as_deref();
        let paginator = Box::pin(query.video_comments(&token.ctoken, visitor_data))
            .await
            .map_err(map_error)?;
        Ok(comments_convert::comments_from(&paginator, -1))
    }

    async fn search(
        &self,
        query: &str,
        filter: SearchFilter,
    ) -> Result<SearchResult, ExtractError> {
        if filter.is_music() {
            // Music filters go through `music_search` (the `/search` route
            // maps them to a `MusicSearchKind` first); this plain search
            // has no music results to give.
            return Ok(SearchResult::default());
        }
        let item_type = match filter {
            // Shorts, films, shows and podcasts have no YouTube search
            // filter of their own: the closest supported behaviour is the
            // plain video filter (docs/inventory/api-routes.md).
            SearchFilter::Videos
            | SearchFilter::Shorts
            | SearchFilter::Films
            | SearchFilter::Shows
            | SearchFilter::Podcasts => Some(ItemType::Video),
            SearchFilter::Streams => Some(ItemType::Video),
            SearchFilter::Channels => Some(ItemType::Channel),
            SearchFilter::Playlists => Some(ItemType::Playlist),
            _ => None,
        };
        let mut rusty_filter = RustySearchFilter::new();
        if let Some(item_type) = item_type {
            rusty_filter = rusty_filter.item_type(item_type);
        }
        if matches!(filter, SearchFilter::Streams) {
            rusty_filter = rusty_filter.feature(Feature::IsLive);
        }
        let client_query = self.client.query();
        let search = Box::pin(client_query.search_filter::<YouTubeItem, _>(query, &rusty_filter))
            .await
            .map_err(map_error)?;
        Ok(search_convert::search_result(
            &search.items,
            item_type,
            search.corrected_query.as_deref(),
            search.visitor_data.as_deref(),
        ))
    }

    async fn search_next(&self, nextpage: &str) -> Result<SearchResult, ExtractError> {
        let token = search_convert::decode_next(nextpage)?;
        let item_type = token.item_type.map(|item_type| item_type.to_item_type());
        let query = self.client.query();
        let paginator = Box::pin(query.continuation::<YouTubeItem, _>(
            token.ctoken,
            token.endpoint,
            token.visitor_data.as_deref(),
        ))
        .await
        .map_err(map_error)?;
        Ok(search_convert::search_result(
            &paginator, item_type, None, None,
        ))
    }

    async fn music_search(
        &self,
        query: &str,
        kind: MusicSearchKind,
    ) -> Result<SearchResult, ExtractError> {
        Box::pin(crate::music_search_fetch::search(&self.client, query, kind)).await
    }

    async fn music_search_next(&self, nextpage: &str) -> Result<SearchResult, ExtractError> {
        Box::pin(crate::music_search_fetch::next(&self.client, nextpage)).await
    }

    async fn suggestions(&self, query: &str) -> Result<Vec<String>, ExtractError> {
        let client_query = self.client.query();
        let suggestions = Box::pin(client_query.search_suggestion(query))
            .await
            .map_err(map_error)?;
        Ok(suggestions)
    }

    async fn channel(&self, id: &str) -> Result<Channel, ExtractError> {
        let query = self.client.query();
        let rusty_channel = Box::pin(query.channel_videos(id))
            .await
            .map_err(map_error)?;
        Ok(channel_convert::channel(&rusty_channel))
    }

    async fn channel_by_name(&self, name: &str) -> Result<Channel, ExtractError> {
        let url = if let Some(handle) = name.strip_prefix('@') {
            format!("https://www.youtube.com/@{handle}")
        } else {
            format!("https://www.youtube.com/user/{name}")
        };
        let query = self.client.query();
        let target = Box::pin(query.resolve_url(&url, false))
            .await
            .map_err(map_resolve_error)?;
        let UrlTarget::Channel { id } = target else {
            return Err(ExtractError::NotFound);
        };
        self.channel(&id).await
    }

    async fn channel_next(&self, _id: &str, nextpage: &str) -> Result<StreamsPage, ExtractError> {
        let token = search_convert::decode_next(nextpage)?;
        let query = self.client.query();
        let paginator = Box::pin(query.continuation::<VideoItem, _>(
            token.ctoken,
            token.endpoint,
            token.visitor_data.as_deref(),
        ))
        .await
        .map_err(map_error)?;
        Ok(channel_convert::channel_page(&paginator, None))
    }

    async fn channel_tab(
        &self,
        data: &str,
        nextpage: Option<&str>,
    ) -> Result<ChannelTabPage, ExtractError> {
        let tab_data = channel_convert::decode_tab_data(data)?;
        let query = self.client.query();
        if let Some(nextpage) = nextpage {
            let token = search_convert::decode_next(nextpage)?;
            return match tab_data.tab.as_str() {
                "shorts" | "livestreams" => {
                    let paginator = Box::pin(query.continuation::<VideoItem, _>(
                        token.ctoken,
                        token.endpoint,
                        token.visitor_data.as_deref(),
                    ))
                    .await
                    .map_err(map_error)?;
                    Ok(channel_convert::channel_tab_page(&paginator, None))
                }
                "playlists" => {
                    let paginator = Box::pin(query.continuation::<PlaylistItem, _>(
                        token.ctoken,
                        token.endpoint,
                        token.visitor_data.as_deref(),
                    ))
                    .await
                    .map_err(map_error)?;
                    Ok(channel_convert::playlist_tab_page(&paginator, None))
                }
                _ => Err(ExtractError::BadTabData),
            };
        }
        match tab_data.tab.as_str() {
            "shorts" => {
                let rusty_channel = Box::pin(
                    query.channel_videos_tab(&tab_data.channel_id, ChannelVideoTab::Shorts),
                )
                .await
                .map_err(map_error)?;
                Ok(channel_convert::channel_tab_page(
                    &rusty_channel.content,
                    rusty_channel.visitor_data.as_deref(),
                ))
            }
            "livestreams" => {
                let rusty_channel =
                    Box::pin(query.channel_videos_tab(&tab_data.channel_id, ChannelVideoTab::Live))
                        .await
                        .map_err(map_error)?;
                Ok(channel_convert::channel_tab_page(
                    &rusty_channel.content,
                    rusty_channel.visitor_data.as_deref(),
                ))
            }
            "playlists" => {
                let rusty_channel = Box::pin(query.channel_playlists(&tab_data.channel_id))
                    .await
                    .map_err(map_error)?;
                Ok(channel_convert::playlist_tab_page(
                    &rusty_channel.content,
                    rusty_channel.visitor_data.as_deref(),
                ))
            }
            _ => Err(ExtractError::BadTabData),
        }
    }

    async fn playlist(&self, id: &str) -> Result<Playlist, ExtractError> {
        let query = self.client.query();
        let rusty_playlist = Box::pin(query.playlist(id)).await.map_err(|e| match e {
            // Browsing a deleted or nonexistent playlist gets an HTTP 400 from
            // YouTube rather than a 404; clients expect "not found" here.
            Error::Extraction(ExtractionError::BadRequest(_)) => ExtractError::NotFound,
            other => map_error(other),
        })?;
        Ok(playlist_convert::playlist(&rusty_playlist))
    }

    async fn playlist_next(&self, _id: &str, nextpage: &str) -> Result<StreamsPage, ExtractError> {
        let token = search_convert::decode_next(nextpage)?;
        let query = self.client.query();
        let paginator = Box::pin(query.continuation::<VideoItem, _>(
            token.ctoken,
            token.endpoint,
            token.visitor_data.as_deref(),
        ))
        .await
        .map_err(map_error)?;
        Ok(playlist_convert::playlist_page(&paginator, None))
    }

    /// `navigation/resolve_url` on the clip URL (rustypipe patch 13 maps
    /// its watch endpoint), like upstream Piped's `resolveClipId`.
    async fn resolve_clip(&self, clip_id: &str) -> Result<VideoId, ExtractError> {
        let url = format!("https://www.youtube.com/clip/{clip_id}");
        let target = Box::pin(self.client.query().resolve_url(&url, false))
            .await
            .map_err(map_resolve_error)?;
        let UrlTarget::Video { id, .. } = target else {
            return Err(ExtractError::NotFound);
        };
        VideoId::try_new(&id).map_err(|_| ExtractError::NotFound)
    }

    fn sabr_player_client(&self) -> SabrPlayerClient {
        self.sabr_player_client
    }

    fn live_client_version(&self, client: SabrPlayerClient) -> Option<String> {
        self.client_versions.get(client)
    }

    async fn fresh_po_token(&self, video_id: &VideoId) -> Option<model::streams::PoToken> {
        let botguard = self.botguard.as_ref()?;
        match botguard.fresh_content_po_token(video_id.as_str()).await {
            Ok(token) => Some(token),
            Err(err) => {
                botguard.warn_once(&format!("PO token refresh failed: {err}"));
                None
            }
        }
    }

    fn sabr_untrusted(&self) -> bool {
        self.botguard.is_some()
            && self
                .attestor
                .as_ref()
                .is_some_and(|attestor| attestor.visitor_data().is_none())
    }

    fn guest_flagged(&self) -> bool {
        self.attestor
            .as_ref()
            .is_some_and(crate::attestor::Attestor::paused)
    }

    fn note_guest_sabr(&self) {
        if let Some(attestor) = &self.attestor {
            attestor.note_guest_sabr();
        }
    }
}

/// The Innertube client identity whose player response feeds a SABR
/// session, for the given SABR player client.
///
/// [`RustyPipeExtractor`]'s stream extraction (via `query.player()`) uses
/// rustypipe's `player_client_order`. With no botguard configured (this
/// project explicitly disables it unless `[youtube.botguard]` names a
/// binary) that order starts with `Ios`, so the `serverAbrStreamingUrl`
/// and `videoPlaybackUstreamerConfig` we serve SABR from are the IOS
/// client's. With botguard enabled the SABR player response instead comes
/// from the configured web-family client (`Mweb`/`Desktop`). A SABR
/// session must present exactly the identity of the client that produced
/// its player response; callers take it from here — the same constants the
/// player request uses — never from a private copy.
pub fn sabr_client_identity(
    client: SabrPlayerClient,
) -> rustypipe::client::InnertubeClientIdentity {
    rustypipe::client::innertube_client_identity(client.client_type())
}

/// The headers besides the user agent that a SABR session of `client`
/// sends: the desktop WEB client's are its browser's (client hints and
/// `Accept-Language`, the same browser as its player request); the app
/// clients send none.
#[must_use]
pub fn sabr_browser_headers(client: SabrPlayerClient) -> Option<Vec<(String, String)>> {
    if client != SabrPlayerClient::Desktop {
        return None;
    }
    let profile = rustypipe::client::browser_profile();
    let mut headers = vec![(
        "accept-language".to_owned(),
        profile.accept_language.clone(),
    )];
    headers.extend(
        profile
            .client_hints()
            .into_iter()
            .map(|(name, value)| (name.to_owned(), value)),
    );
    Some(headers)
}

/// Warns that the plain `/streams` path falls back from VISIONOS. Silent
/// before (12-23): the only trace was `c=IOS` in the links, which stop
/// after about a minute.
fn warn_visionos_failed(video_id: &VideoId, error: &ExtractError) {
    warn(&format!(
        "streams: {video_id}: the VISIONOS client failed ({error}); \
         plain links come from IOS/TV, which stop after about a minute \
         on long videos"
    ));
}

/// Writes `message` to stderr at warn level, in the server log's format
/// (this crate has no logger).
fn warn(message: &str) {
    let timestamp = time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default();
    eprintln!("{timestamp} WARN {message}");
}

#[cfg(test)]
mod tests {
    use super::*;

    /// yt-get-watch: the signed-in fetch's `get_watch` body has the
    /// browser's fields in the browser's order (capture 2026-12-27; the
    /// browser's `params` comes from the clicked link and is left out).
    #[test]
    fn the_get_watch_body_is_laid_out_like_the_browsers() {
        let body = rustypipe::client::get_watch_request_layout("dQw4w9WgXcQ", "20802");
        let expected = concat!(
            r#"{"playerRequest":{"videoId":"dQw4w9WgXcQ","playbackContext":{"#,
            r#""contentPlaybackContext":{"currentUrl":"/watch?v=dQw4w9WgXcQ","vis":0,"#,
            r#""splay":false,"autoCaptionsDefaultOn":false,"autonavState":"STATE_NONE","#,
            r#""html5Preference":"HTML5_PREF_WANTS","signatureTimestamp":20802,"#,
            r#""referer":"https://www.youtube.com/","lactMilliseconds":"-1","#,
            r#""watchAmbientModeContext":{"hasShownAmbientMode":true,"watchAmbientModeEnabled":true}},"#,
            r#""devicePlaybackCapabilities":{"supportsVp9Encoding":true,"supportXhr":true}},"#,
            r#""racyCheckOk":true,"contentCheckOk":true},"#,
            r#""watchNextRequest":{"videoId":"dQw4w9WgXcQ","racyCheckOk":true,"contentCheckOk":true,"#,
            r#""autonavState":"STATE_NONE","playbackContext":{"vis":0,"lactMilliseconds":"-1"},"#,
            r#""captionsRequested":false}}"#,
        );
        assert_eq!(body, expected, "the get_watch body layout");
    }

    /// A login rejection in the signed-in path is the user's credential
    /// problem, not a server throttle; everything else maps as usual.
    #[test]
    fn credentialed_errors_keep_login_rejections_apart() {
        let rejected = map_credentialed_error(Error::Auth(rustypipe::error::AuthError::NoLogin));
        assert!(
            matches!(rejected, ExtractError::CredentialsRejected),
            "{rejected:?}"
        );
        let other = map_credentialed_error(Error::Other("x".into()));
        assert!(matches!(other, ExtractError::Upstream(_)), "{other:?}");
    }

    /// Plain stream URLs come from VISIONOS first (IOS URLs stop after
    /// about a minute without a PO token); the botguard-less SABR path
    /// stays on IOS, the identity its session presents.
    #[test]
    fn plain_streams_prefer_visionos_and_sabr_stays_on_ios() {
        assert_eq!(
            PREFERRED_PLAIN_PLAYER_CLIENTS,
            &[rustypipe::client::ClientType::VisionOs]
        );
        assert_eq!(
            PLAIN_PLAYER_CLIENTS.first(),
            Some(&rustypipe::client::ClientType::Ios),
            "the fallback keeps the old order"
        );
        assert_eq!(
            SABR_PLAIN_PLAYER_CLIENTS.first(),
            Some(&rustypipe::client::ClientType::Ios)
        );
    }

    /// Signed-in fetches always use the desktop web client: cookies only
    /// authenticate browser clients, and MWEB keeps the age wall.
    #[test]
    fn signed_in_fetches_use_the_desktop_client() {
        assert_eq!(signed_in_player_client(), SabrPlayerClient::Desktop);
    }

    /// The identity a SABR session must present is the identity of the
    /// client that actually produced the player response: the first
    /// client in rustypipe's player order, with the same values.
    #[test]
    fn sabr_identity_matches_the_extractor_player_client() {
        let client = RustyPipe::builder().build().expect("client builds offline");
        let order = client.query().player_client_order();
        let producing = order[0];
        assert_eq!(
            producing,
            rustypipe::client::ClientType::Ios,
            "player_client_order changed: the SABR identity must follow the first client"
        );
        assert_eq!(
            sabr_client_identity(SabrPlayerClient::Ios),
            rustypipe::client::innertube_client_identity(producing),
            "SABR identity drifted from the extractor's client values"
        );
        let identity = sabr_client_identity(SabrPlayerClient::Ios);
        assert_eq!(
            identity.client_name, 5,
            "IOS is clientName 5 in the Innertube enum"
        );
        assert!(!identity.client_version.is_empty());
        assert!(identity.user_agent.starts_with("com.google.ios.youtube/"));
    }

    /// The web-family SABR players carry the web identities: MWEB is
    /// clientName 2, desktop WEB is clientName 1 (yt-sabr-4a).
    #[test]
    fn sabr_identity_follows_the_configured_sabr_player_client() {
        let mweb = sabr_client_identity(SabrPlayerClient::Mweb);
        assert_eq!(mweb.client_name, 2, "MWEB is clientName 2");
        assert!(
            mweb.user_agent.starts_with("Mozilla/"),
            "MWEB presents as a browser"
        );
        let desktop = sabr_client_identity(SabrPlayerClient::Desktop);
        assert_eq!(desktop.client_name, 1, "WEB is clientName 1");
        assert!(
            desktop.user_agent.starts_with("Mozilla/"),
            "desktop presents as a browser"
        );
    }

    /// Only the web-family names are configurable.
    #[test]
    fn sabr_player_client_config_parsing() {
        assert_eq!(
            SabrPlayerClient::from_config("mweb"),
            Ok(SabrPlayerClient::Mweb)
        );
        assert_eq!(
            SabrPlayerClient::from_config(" Desktop "),
            Ok(SabrPlayerClient::Desktop)
        );
        assert!(SabrPlayerClient::from_config("ios").is_err());
        assert!(SabrPlayerClient::from_config("tv").is_err());
    }

    /// Botguard is opt-in: the plain extractor has no sidecar and SABR
    /// stays on IOS; `with_botguard` records the sidecar and client, and
    /// a missing binary fails typed instead of panicking.
    #[test]
    fn botguard_is_explicit_config_only() {
        let dir =
            std::env::temp_dir().join(format!("renard-botguard-config-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let plain = RustyPipeExtractor::new(&dir).expect("plain builds");
        assert!(plain.botguard().is_none(), "new() must not enable botguard");
        assert_eq!(plain.sabr_player_client(), SabrPlayerClient::Ios);

        let fake =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/fake-botguard");
        let config = crate::botguard::BotguardConfig {
            bin: fake,
            snapshot_file: dir.join("bg_snapshot.bin"),
        };
        let enabled = RustyPipeExtractor::with_botguard(&dir, config, SabrPlayerClient::Mweb)
            .expect("builds");
        assert!(enabled.botguard().is_some());
        assert_eq!(enabled.sabr_player_client(), SabrPlayerClient::Mweb);

        let missing = crate::botguard::BotguardConfig {
            bin: dir.join("definitely-not-installed"),
            snapshot_file: dir.join("bg_snapshot.bin"),
        };
        let error = match RustyPipeExtractor::with_botguard(&dir, missing, SabrPlayerClient::Mweb) {
            Ok(_) => panic!("a missing binary must fail typed"),
            Err(error) => error,
        };
        assert!(
            matches!(error, ExtractError::Botguard { .. }),
            "missing binary must be ExtractError::Botguard, got {error}"
        );
        std::fs::remove_dir_all(&dir).ok();
    }
}
