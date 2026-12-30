//! An outbound rate limit and circuit breaker over an inner [`Extractor`].

use std::future::Future;
use std::num::NonZeroU32;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use governor::{DefaultDirectRateLimiter, Quota, RateLimiter};
use tokio::sync::Semaphore;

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
use crate::rate_limited_extractor::rate_config::RateLimitConfig;
use crate::rate_limited_extractor::throttle::{ThrottleScope, throttle_scope};
use crate::rusty_pipe_extractor::SabrPlayerClient;

/// The circuit breaker: while open, outbound calls fail fast.
struct Breaker {
    /// When the breaker closes again for every fetch; `None` while closed.
    open_until: Option<Instant>,
    /// The backoff used the next time an all-fetch throttle is seen.
    current_backoff: Duration,
    /// fix-guest-cutoff: when guest fetches may go out again after YouTube
    /// refused this server's guests (bot check); signed-in fetches pass.
    guest_open_until: Option<Instant>,
    /// The backoff used the next time a guest refusal is seen.
    guest_backoff: Duration,
}

/// Who an outbound call fetches as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Caller {
    /// Anonymous: stopped by either cutoff.
    Guest,
    /// As a viewer, with their own YouTube cookies: stopped only by the
    /// all-fetch cutoff.
    SignedIn,
}

/// A decorator that throttles outbound calls to a steady rate (plus burst),
/// caps their concurrency, and short-circuits to
/// [`ExtractError::Throttled`] after a throttle error until a backoff
/// elapses (doubling each time, capped by [`RateLimitConfig::backoff_max`]).
pub struct RateLimitedExtractor<E> {
    inner: Arc<E>,
    limiter: DefaultDirectRateLimiter,
    semaphore: Arc<Semaphore>,
    breaker: Mutex<Breaker>,
    backoff_initial: Duration,
    backoff_max: Duration,
}

impl<E> RateLimitedExtractor<E> {
    /// Wraps `inner` with the outbound limits in `config`.
    ///
    /// # Panics
    /// Panics when `requests_per_second` or `burst` is zero.
    pub fn new(inner: E, config: RateLimitConfig) -> Self {
        let quota = Quota::per_second(
            NonZeroU32::new(config.requests_per_second)
                .expect("rate limit config: requests_per_second must be positive"),
        )
        .allow_burst(
            NonZeroU32::new(config.burst).expect("rate limit config: burst must be positive"),
        );
        Self {
            inner: Arc::new(inner),
            limiter: RateLimiter::direct(quota),
            semaphore: Arc::new(Semaphore::new(config.max_concurrent)),
            breaker: Mutex::new(Breaker {
                open_until: None,
                current_backoff: config.backoff_initial,
                guest_open_until: None,
                guest_backoff: config.backoff_initial,
            }),
            backoff_initial: config.backoff_initial,
            backoff_max: config.backoff_max,
        }
    }

    /// Runs one guest upstream call behind the breaker, the concurrency cap
    /// and the rate limiter; see [`RateLimitedExtractor::guarded_as`].
    async fn guarded<R, Fut>(&self, invoke: Fut) -> Result<R, ExtractError>
    where
        Fut: Future<Output = Result<R, ExtractError>>,
    {
        self.guarded_as(Caller::Guest, invoke).await
    }

    /// Runs one upstream call as `caller` behind the breaker, the
    /// concurrency cap and the rate limiter. A throttle error opens the
    /// cutoff of its scope ([`ThrottleScope`]); a guest refusal seen by a
    /// signed-in call is that account's, and opens nothing. A success
    /// resets the backoff of every cutoff the call was subject to.
    async fn guarded_as<R, Fut>(&self, caller: Caller, invoke: Fut) -> Result<R, ExtractError>
    where
        Fut: Future<Output = Result<R, ExtractError>>,
    {
        if self.breaker_open(caller) {
            return Err(ExtractError::Throttled);
        }
        let permit = self
            .semaphore
            .acquire()
            .await
            .expect("outbound semaphore is never closed");
        self.limiter.until_ready().await;
        // A call that waited for its turn may find that another call has
        // opened a cutoff meanwhile: it fails like a call made while the
        // cutoff was already open, instead of reaching YouTube anyway.
        if self.breaker_open(caller) {
            return Err(ExtractError::Throttled);
        }
        let result = invoke.await;
        drop(permit);
        let mut breaker = self.breaker.lock().expect("breaker mutex poisoned");
        match result {
            Ok(value) => {
                breaker.current_backoff = self.backoff_initial;
                if caller == Caller::Guest {
                    breaker.guest_backoff = self.backoff_initial;
                }
                Ok(value)
            }
            Err(error) => {
                match (throttle_scope(&error), caller) {
                    (Some(ThrottleScope::All), _) => {
                        breaker.open_until = Some(Instant::now() + breaker.current_backoff);
                        breaker.current_backoff =
                            (breaker.current_backoff * 2).min(self.backoff_max);
                    }
                    (Some(ThrottleScope::Guest), Caller::Guest) => {
                        breaker.guest_open_until = Some(Instant::now() + breaker.guest_backoff);
                        breaker.guest_backoff = (breaker.guest_backoff * 2).min(self.backoff_max);
                    }
                    _ => {}
                }
                Err(error)
            }
        }
    }

    /// Whether a cutoff stops `caller` right now (never across an await).
    fn breaker_open(&self, caller: Caller) -> bool {
        let breaker = self.breaker.lock().expect("breaker mutex poisoned");
        let now = Instant::now();
        let open = |until: Option<Instant>| until.is_some_and(|until| now < until);
        open(breaker.open_until) || (caller == Caller::Guest && open(breaker.guest_open_until))
    }
}

impl<E: Extractor + Send + Sync + 'static> Extractor for RateLimitedExtractor<E> {
    /// Fetches the `GET /streams/{videoId}` payload for `video_id`.
    fn streams(
        &self,
        video_id: &VideoId,
    ) -> impl Future<Output = Result<Streams, ExtractError>> + Send {
        let video_id = video_id.clone();
        let inner = self.inner.clone();
        self.guarded(Box::pin(async move { inner.streams(&video_id).await }))
    }

    /// The SABR path stays rate limited and keeps reaching the inner
    /// extractor's `streams_fresh` (which carries the SABR inputs and,
    /// with botguard, the PO token).
    fn streams_fresh(
        &self,
        video_id: &VideoId,
    ) -> impl Future<Output = Result<Streams, ExtractError>> + Send {
        let video_id = video_id.clone();
        let inner = self.inner.clone();
        self.guarded(Box::pin(
            async move { inner.streams_fresh(&video_id).await },
        ))
    }

    /// A signed-in fetch is still an outbound YouTube request: same rate
    /// limit and circuit breaker.
    fn streams_with_credentials(
        &self,
        video_id: &VideoId,
        credentials: &Credentials,
    ) -> impl Future<Output = Result<Streams, ExtractError>> + Send {
        let video_id = video_id.clone();
        let credentials = credentials.clone();
        let inner = self.inner.clone();
        self.guarded_as(
            Caller::SignedIn,
            Box::pin(async move {
                inner
                    .streams_with_credentials(&video_id, &credentials)
                    .await
            }),
        )
    }

    /// Passed straight through (yt-watch-reports): a report is a small
    /// beacon a watching browser sends anyway, so it neither waits for the
    /// player-call limit nor counts toward the circuit breaker.
    fn send_watch_report(
        &self,
        url: &str,
        video_id: &VideoId,
        credentials: &Credentials,
    ) -> impl Future<Output = Result<(), ExtractError>> + Send {
        self.inner.send_watch_report(url, video_id, credentials)
    }

    /// Fetches the first page of the video's comments.
    fn comments(
        &self,
        video_id: &VideoId,
    ) -> impl Future<Output = Result<CommentsPage, ExtractError>> + Send {
        let video_id = video_id.clone();
        let inner = self.inner.clone();
        self.guarded(Box::pin(async move { inner.comments(&video_id).await }))
    }

    /// Fetches the next comments page encoded in `nextpage` (also used for
    /// a comment's replies).
    fn comments_next(
        &self,
        video_id: &VideoId,
        nextpage: &str,
    ) -> impl Future<Output = Result<CommentsPage, ExtractError>> + Send {
        let video_id = video_id.clone();
        let nextpage = nextpage.to_owned();
        let inner = self.inner.clone();
        self.guarded(Box::pin(async move {
            inner.comments_next(&video_id, &nextpage).await
        }))
    }

    /// Searches YouTube with `query`, restricted to the item types in `filter`.
    fn search(
        &self,
        query: &str,
        filter: SearchFilter,
    ) -> impl Future<Output = Result<SearchResult, ExtractError>> + Send {
        let query = query.to_owned();
        let inner = self.inner.clone();
        self.guarded(Box::pin(async move { inner.search(&query, filter).await }))
    }

    /// Fetches the next search page encoded in `nextpage`.
    fn search_next(
        &self,
        nextpage: &str,
    ) -> impl Future<Output = Result<SearchResult, ExtractError>> + Send {
        let nextpage = nextpage.to_owned();
        let inner = self.inner.clone();
        self.guarded(Box::pin(async move { inner.search_next(&nextpage).await }))
    }

    /// Fetches the first page of a music search of the given `kind`.
    fn music_search(
        &self,
        query: &str,
        kind: MusicSearchKind,
    ) -> impl Future<Output = Result<SearchResult, ExtractError>> + Send {
        let query = query.to_owned();
        let inner = self.inner.clone();
        self.guarded(Box::pin(
            async move { inner.music_search(&query, kind).await },
        ))
    }

    /// Fetches the next music search page encoded in `nextpage`.
    fn music_search_next(
        &self,
        nextpage: &str,
    ) -> impl Future<Output = Result<SearchResult, ExtractError>> + Send {
        let nextpage = nextpage.to_owned();
        let inner = self.inner.clone();
        self.guarded(Box::pin(
            async move { inner.music_search_next(&nextpage).await },
        ))
    }

    /// Returns YouTube search suggestions for the partial `query`.
    fn suggestions(
        &self,
        query: &str,
    ) -> impl Future<Output = Result<Vec<String>, ExtractError>> + Send {
        let query = query.to_owned();
        let inner = self.inner.clone();
        self.guarded(Box::pin(async move { inner.suggestions(&query).await }))
    }

    /// Fetches the channel with ID `id` (its Videos tab and metadata).
    fn channel(&self, id: &str) -> impl Future<Output = Result<Channel, ExtractError>> + Send {
        let id = id.to_owned();
        let inner = self.inner.clone();
        self.guarded(Box::pin(async move { inner.channel(&id).await }))
    }

    /// Fetches the channel by its name or `@handle`.
    fn channel_by_name(
        &self,
        name: &str,
    ) -> impl Future<Output = Result<Channel, ExtractError>> + Send {
        let name = name.to_owned();
        let inner = self.inner.clone();
        self.guarded(Box::pin(async move { inner.channel_by_name(&name).await }))
    }

    /// Fetches the channel's next Videos page encoded in `nextpage`.
    fn channel_next(
        &self,
        id: &str,
        nextpage: &str,
    ) -> impl Future<Output = Result<StreamsPage, ExtractError>> + Send {
        let id = id.to_owned();
        let nextpage = nextpage.to_owned();
        let inner = self.inner.clone();
        self.guarded(Box::pin(
            async move { inner.channel_next(&id, &nextpage).await },
        ))
    }

    /// Fetches a page of the channel tab whose data is in `data`.
    fn channel_tab(
        &self,
        data: &str,
        nextpage: Option<&str>,
    ) -> impl Future<Output = Result<ChannelTabPage, ExtractError>> + Send {
        let data = data.to_owned();
        let nextpage = nextpage.map(ToOwned::to_owned);
        let inner = self.inner.clone();
        self.guarded(Box::pin(async move {
            inner.channel_tab(&data, nextpage.as_deref()).await
        }))
    }

    /// Fetches the playlist with ID `id`.
    fn playlist(&self, id: &str) -> impl Future<Output = Result<Playlist, ExtractError>> + Send {
        let id = id.to_owned();
        let inner = self.inner.clone();
        self.guarded(Box::pin(async move { inner.playlist(&id).await }))
    }

    /// Fetches the playlist's next page encoded in `nextpage`.
    fn playlist_next(
        &self,
        id: &str,
        nextpage: &str,
    ) -> impl Future<Output = Result<StreamsPage, ExtractError>> + Send {
        let id = id.to_owned();
        let nextpage = nextpage.to_owned();
        let inner = self.inner.clone();
        self.guarded(Box::pin(async move {
            inner.playlist_next(&id, &nextpage).await
        }))
    }

    /// Resolves a clip id (one outbound request, rate limited).
    fn resolve_clip(
        &self,
        clip_id: &str,
    ) -> impl Future<Output = Result<VideoId, ExtractError>> + Send {
        let clip_id = clip_id.to_owned();
        let inner = self.inner.clone();
        self.guarded(Box::pin(async move { inner.resolve_clip(&clip_id).await }))
    }

    fn sabr_player_client(&self) -> SabrPlayerClient {
        self.inner.sabr_player_client()
    }

    fn live_client_version(&self, client: SabrPlayerClient) -> Option<String> {
        self.inner.live_client_version(client)
    }

    fn fresh_po_token(
        &self,
        video_id: &VideoId,
    ) -> impl Future<Output = Option<model::streams::PoToken>> + Send {
        self.inner.fresh_po_token(video_id)
    }

    fn sabr_untrusted(&self) -> bool {
        self.inner.sabr_untrusted()
    }

    fn guest_flagged(&self) -> bool {
        self.inner.guest_flagged()
    }

    fn note_guest_sabr(&self) {
        self.inner.note_guest_sabr();
    }
}
