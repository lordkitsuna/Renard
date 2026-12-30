//! The SABR serving state (yt-sabr-3b): the live [`sabr::SabrStream`]s
//! behind the DASH manifest and the `/proxy/sabr/...` segment routes.
//!
//! One [`SabrServe`] lives in [`crate::ApiState`]. It owns the keyed
//! stream table (3a's [`SabrStreamTable`], so its total/per-user limits
//! apply), the unguessable session ids (`sid`) embedded in every signed
//! segment URL, and the idle sweep the server runs periodically. Clients
//! only ever see the `/proxy/sabr/{sid}/...` URLs; the SABR session URL,
//! its config and the signed query never leave this process.
//!
//! Owner keys: an authenticated caller is keyed by its user id; an
//! anonymous caller by a bucket of its client address — the IPv4 /24 or
//! IPv6 /64 network, never the full address — so one household shares a
//! quota and one noisy client cannot open the whole table.

use std::collections::BTreeMap;
use std::collections::HashMap;
use std::collections::VecDeque;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::Bytes;
use tokio::time::Instant;

use extractor::Extractor;
use model::credentials::Credentials;
use model::streams::PipedStream;
use model::streams::Streams;
use model::video_id::VideoId;
use sabr::FormatDescription;
use sabr::FormatId;
use sabr::FormatKey;
use sabr::HttpSabrTransport;
use sabr::SabrClientIdentity;
use sabr::SabrFormat;
use sabr::SabrInnertubeClient;
use sabr::SabrStartInput;
use sabr::SabrStream;
use sabr::SabrStreamKey;
use sabr::SabrStreamTable;
use sabr::SabrTableError;
use sabr::StreamError;
use sabr::StreamLimits;
use sabr::StreamReadiness;
use sabr::TableLimits;
use sabr::browser_state::{CapabilityFormat, MediaCapabilities};

use crate::api_error::ApiError;

/// How often the server task calls [`SabrServe::sweep`].
pub const SABR_SWEEP_PERIOD: Duration = Duration::from_secs(30);

/// The table limits in force when the config names none.
pub const DEFAULT_SABR_TABLE_LIMITS: TableLimits = TableLimits {
    max_streams_total: sabr::DEFAULT_MAX_STREAMS_TOTAL,
    max_streams_per_user: sabr::DEFAULT_MAX_STREAMS_PER_USER,
    max_guest_streams: sabr::DEFAULT_MAX_GUEST_STREAMS,
    idle_timeout: sabr::DEFAULT_IDLE_TIMEOUT,
};

/// A fake stream source injected by tests: registered under a fresh sid
/// exactly like a real stream, but answering from memory (no SABR
/// session). Production code never calls it.
///
/// The methods box their futures on purpose: the trait is used as
/// `Arc<dyn SabrSegmentSource>`, so it must stay dyn-compatible.
pub trait SabrSegmentSource: Send + Sync + 'static {
    /// The format's init segment bytes.
    fn get_init(
        &self,
        format: &FormatId,
    ) -> Pin<Box<dyn Future<Output = Result<Bytes, StreamError>> + Send + '_>>;
    /// Segment `sequence` of `format`.
    fn get_segment(
        &self,
        format: &FormatId,
        sequence: i64,
    ) -> Pin<Box<dyn Future<Output = Result<Bytes, StreamError>> + Send + '_>>;
    /// The formats this source can serve.
    fn formats(&self) -> Vec<FormatDescription>;
    /// The mime type the stream reported for one format, if it named one
    /// (what each segment answer's `Content-Type` says).
    fn mime_type(&self, key: &FormatKey) -> Option<String> {
        self.formats()
            .into_iter()
            .find(|description| description.key == *key)
            .and_then(|description| description.mime_type)
    }
    /// Whether no request has touched this source for `idle_timeout`.
    fn is_idle(&self, idle_timeout: Duration, now: Instant) -> bool;
    /// How far the upstream session got; the manifest waits for an answer
    /// and falls back when the session ended. Sources without a session
    /// (test fakes) are always answered.
    fn readiness(&self) -> StreamReadiness {
        StreamReadiness::Answered
    }
    /// When the wait YouTube announced before its first media ends, while
    /// still ahead (see `SabrStream::server_wait_until`); the manifest
    /// waits past it. Test fakes announce none.
    fn server_wait_until(&self) -> Option<tokio::time::Instant> {
        None
    }

    /// Whether the player response behind this source scheduled an ad
    /// (its first wait is then the ad break). Test fakes schedule none.
    fn ad_break_scheduled(&self) -> bool {
        false
    }
}

/// The owner-bucket prefix of a caller who is not signed in (see
/// [`crate::sabr_proxy::owner_for`]): every guest of one address network
/// shares that bucket.
pub(crate) const ANON_OWNER_PREFIX: &str = "anon-";

/// Whether `owner` is a shared guest bucket rather than one user's.
fn is_shared_owner(owner: &str) -> bool {
    owner.starts_with(ANON_OWNER_PREFIX)
}

/// The (owner, video) key of the stream table.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SabrKey {
    /// The owner bucket: `"u{user id}"` or `"anon-{address bucket}"`.
    pub owner: String,
    /// The video id.
    pub video_id: String,
}

impl SabrStreamKey for SabrKey {
    type Owner = String;

    fn owner(&self) -> String {
        self.owner.clone()
    }

    fn is_guest(&self) -> bool {
        is_shared_owner(&self.owner)
    }
}

/// Why opening a stream for a caller failed, in caller-safe words.
#[derive(Debug)]
pub enum SabrServeError {
    /// The table holds its configured maximum of streams.
    TableFull,
    /// This owner holds its configured maximum.
    UserFull,
    /// The stream could not be opened or the video has no SABR inputs.
    Unavailable,
}

impl From<SabrServeError> for ApiError {
    fn from(error: SabrServeError) -> ApiError {
        match error {
            SabrServeError::TableFull => {
                ApiError::service_unavailable("too many SABR streams are open right now")
            }
            SabrServeError::UserFull => {
                ApiError::service_unavailable("this client already has too many open streams")
            }
            SabrServeError::Unavailable => ApiError::not_found("no SABR stream for this video"),
        }
    }
}

/// One live sid binding: the source and the owner it belongs to.
#[derive(Clone)]
struct SidEntry {
    source: Arc<dyn SabrSegmentSource>,
    key: SabrKey,
}

/// A stream opened (or reused) for one caller.
pub struct SabrOpen {
    /// The sid to embed in this caller's segment URLs.
    pub sid: String,
    /// The source serving the bytes.
    pub source: Arc<dyn SabrSegmentSource>,
    /// The formats the stream selected, in stream order.
    pub formats: Vec<FormatDescription>,
}

/// A wait YouTube announced before a stream's first media
/// ([`SabrServe::hold`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SabrHold {
    /// How much of the wait is left.
    pub remaining: std::time::Duration,
    /// Whether the player answer scheduled an ad: the wait is the ad break.
    pub ad_break: bool,
}

/// The SABR serving state shared by the API handlers.
pub struct SabrServe {
    table: SabrStreamTable<SabrKey>,
    limits: TableLimits,
    prefer_sabr: bool,
    sids: Mutex<HashMap<String, SidEntry>>,
    /// The one sid currently handed out per (owner, video), so repeated
    /// manifest requests reuse one session instead of opening another.
    key_sids: Mutex<HashMap<SabrKey, String>>,
    /// Per-stream init fallbacks (see [`init_fallbacks`]), living and
    /// dying with the table entry they belong to.
    fallbacks: Mutex<HashMap<SabrKey, Arc<Mutex<InitFallbacks>>>>,
    /// The Innertube client whose player response feeds SABR (yt-sabr-4a):
    /// IOS while botguard is off, the configured web-family client with
    /// it. The session identity and transport UA must match it.
    identity_client: extractor::SabrPlayerClient,
}

impl std::fmt::Debug for SabrServe {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Counts only: sids are secrets, never printed.
        f.debug_struct("SabrServe")
            .field(
                "sids",
                &self.sids.lock().map(|sids| sids.len()).unwrap_or(0),
            )
            .field("prefer_sabr", &self.prefer_sabr)
            .finish_non_exhaustive()
    }
}

impl Default for SabrServe {
    fn default() -> Self {
        Self::new(
            DEFAULT_SABR_TABLE_LIMITS,
            false,
            extractor::SabrPlayerClient::Ios,
        )
    }
}

impl SabrServe {
    /// SABR stream sessions handed out right now (admin overview).
    pub fn session_count(&self) -> usize {
        self.sids.lock().unwrap_or_else(|e| e.into_inner()).len()
    }
}

impl SabrServe {
    /// The serving state for the configured limits, preference and SABR
    /// player client (the extractor must fetch its SABR player response
    /// with the same client, or the session identity will not match).
    #[must_use]
    pub fn new(
        limits: TableLimits,
        prefer_sabr: bool,
        identity_client: extractor::SabrPlayerClient,
    ) -> Self {
        Self {
            table: SabrStreamTable::new(limits.clone()),
            limits,
            prefer_sabr,
            sids: Mutex::new(HashMap::new()),
            key_sids: Mutex::new(HashMap::new()),
            fallbacks: Mutex::new(HashMap::new()),
            identity_client,
        }
    }

    /// Whether `prefer_sabr` makes the manifest routes prefer a SABR
    /// session even when plain adaptive streams exist.
    #[must_use]
    pub fn prefer_sabr(&self) -> bool {
        self.prefer_sabr
    }

    /// The live source for `sid`, but only for a caller whose owner
    /// bucket is the one the sid was opened for. A wrong owner or an
    /// unknown/expired sid is indistinguishable: both return `None`.
    #[must_use]
    pub fn stream_for(&self, sid: &str, owner: &str) -> Option<Arc<dyn SabrSegmentSource>> {
        let sids = self.sids.lock().ok()?;
        let entry = sids.get(sid)?;
        (entry.key.owner == owner).then(|| Arc::clone(&entry.source))
    }

    /// The stream for (owner, video), opening one with a fresh (uncached)
    /// player response when the table has none. Concurrent callers of one
    /// key share the single open.
    pub async fn open_stream<E>(
        &self,
        extractor: &Arc<E>,
        video_id: &VideoId,
        owner: String,
    ) -> Result<SabrOpen, SabrServeError>
    where
        E: Extractor + Send + Sync + 'static,
    {
        self.open_stream_signed_in(extractor, video_id, owner, None)
            .await
    }

    /// [`SabrServe::open_stream`] for a signed-in viewer (yt-auth-4): when
    /// YouTube refuses the guest fetch with a sign-in, bot or age wall (or
    /// the guest cutoff a bot check opened: [`extractor::ExtractError::is_guest_refusal`]) and
    /// `credentials` (the viewer's own stored cookies) are given, the
    /// player response is fetched once more AS the viewer. The stream is
    /// keyed by `owner` (the viewer's own bucket), so nobody else is ever
    /// served it; a shared guest bucket never gets the credentials (see
    /// [`SabrServe::open_stream_fetched`]).
    pub async fn open_stream_signed_in<E>(
        &self,
        extractor: &Arc<E>,
        video_id: &VideoId,
        owner: String,
        credentials: Option<Credentials>,
    ) -> Result<SabrOpen, SabrServeError>
    where
        E: Extractor + Send + Sync + 'static,
    {
        let credentials = credentials.filter(|_| !is_shared_owner(&owner));
        let key = SabrKey {
            owner,
            video_id: video_id.as_str().to_string(),
        };
        if let Some(open) = self.reused(&key) {
            return Ok(open);
        }
        self.open_keyed(extractor, key, credentials, false, None)
            .await
    }

    /// [`SabrServe::open_stream`] from a player response the caller
    /// fetched AS the viewer (fix-kept-dash): the manifest needs those
    /// streams' metadata anyway, and a second signed-in fetch would only
    /// repeat it. A credentialed fetch is never cached, so `streams`
    /// still carries the SABR inputs.
    ///
    /// A shared guest bucket is refused: the viewer's own answer must
    /// never be filed where every guest of their network would reuse it
    /// (the viewer's second lookup failing, a session ending mid-request).
    pub async fn open_stream_fetched<E>(
        &self,
        extractor: &Arc<E>,
        video_id: &VideoId,
        owner: String,
        streams: Streams,
    ) -> Result<SabrOpen, SabrServeError>
    where
        E: Extractor + Send + Sync + 'static,
    {
        if is_shared_owner(&owner) {
            return Err(SabrServeError::Unavailable);
        }
        let key = SabrKey {
            owner,
            video_id: video_id.as_str().to_string(),
        };
        if let Some(open) = self.reused(&key) {
            return Ok(open);
        }
        self.open_keyed(extractor, key, None, false, Some(streams))
            .await
    }

    /// [`SabrServe::open_stream`] for a viewer whose YouTube session the
    /// session keeper holds (sabr-web-4): the player response is fetched
    /// AS the viewer first, for every video. When YouTube refuses it, the
    /// guest fetch takes over, unless the attestor has no trusted visitor
    /// (a guest web-client session would then be refused after a minute;
    /// failing now lets the manifest serve plain links at once). A shared
    /// guest bucket is refused, as in [`SabrServe::open_stream_fetched`].
    pub async fn open_stream_kept<E>(
        &self,
        extractor: &Arc<E>,
        video_id: &VideoId,
        owner: String,
        credentials: Credentials,
    ) -> Result<SabrOpen, SabrServeError>
    where
        E: Extractor + Send + Sync + 'static,
    {
        if is_shared_owner(&owner) {
            return Err(SabrServeError::Unavailable);
        }
        let key = SabrKey {
            owner,
            video_id: video_id.as_str().to_string(),
        };
        if let Some(open) = self.reused(&key) {
            return Ok(open);
        }
        self.open_keyed(extractor, key, Some(credentials), true, None)
            .await
    }

    /// Opens (or joins the open of) the stream for `key` and registers it.
    async fn open_keyed<E>(
        &self,
        extractor: &Arc<E>,
        key: SabrKey,
        credentials: Option<Credentials>,
        signed_in_first: bool,
        fetched: Option<Streams>,
    ) -> Result<SabrOpen, SabrServeError>
    where
        E: Extractor + Send + Sync + 'static,
    {
        let fallbacks = self.fallback_holder(&key);
        let opened = self
            .open_table_stream(
                extractor,
                &key,
                &fallbacks,
                credentials,
                signed_in_first,
                fetched,
            )
            .await?;
        let source: Arc<dyn SabrSegmentSource> =
            Arc::new(StreamSource::new(opened.clone(), fallbacks, &key.video_id));
        let sid = self.register(&key, &source);
        Ok(SabrOpen {
            sid,
            source,
            formats: opened.formats(),
        })
    }

    /// The wait YouTube announced for the stream of `key` that is still
    /// ahead, and whether its player answer scheduled an ad (sabr-hold:
    /// the player says why the video has not started). `None` when no
    /// stream is open for `key` or no wait is ahead. Asks YouTube nothing.
    pub fn hold(&self, key: &SabrKey) -> Option<SabrHold> {
        let sid = self.key_sids.lock().ok()?.get(key).cloned()?;
        let source = self.sids.lock().ok()?.get(&sid)?.source.clone();
        let until = source.server_wait_until()?;
        Some(SabrHold {
            remaining: until.saturating_duration_since(tokio::time::Instant::now()),
            ad_break: source.ad_break_scheduled(),
        })
    }

    /// The live stream for `key` plus its current sid, when both still
    /// exist, belong together and the session has not ended
    /// (fix-sabr-ended: an ended one was handed out again until the idle
    /// sweep, every retry keeping it alive, so the video fell back to
    /// plain links, or a SABR-only one answered "retry shortly", for
    /// minutes; skipping it lets the table replace it, web-4).
    fn reused(&self, key: &SabrKey) -> Option<SabrOpen> {
        let sid = self.key_sids.lock().ok()?.get(key).cloned()?;
        let entry = self.sids.lock().ok()?.get(&sid).cloned()?;
        if entry.source.readiness() == StreamReadiness::Ended {
            return None;
        }
        (entry.key == *key).then(|| {
            let source = entry.source;
            let formats = source.formats();
            SabrOpen {
                sid,
                source,
                formats,
            }
        })
    }

    /// The shared init-fallback map for `key`, created on first use and
    /// dropped by [`SabrServe::sweep`] once the table forgets the stream.
    fn fallback_holder(&self, key: &SabrKey) -> Arc<Mutex<InitFallbacks>> {
        let mut registry = match self.fallbacks.lock() {
            Ok(registry) => registry,
            Err(poisoned) => poisoned.into_inner(),
        };
        if let Some(holder) = registry.get(key) {
            return Arc::clone(holder);
        }
        let holder = Arc::new(Mutex::new(HashMap::new()));
        registry.insert(key.clone(), Arc::clone(&holder));
        holder
    }

    /// Run the table's single-flight open for `key`. A real open fills
    /// `fallbacks` with the new player response's init URLs; a reused
    /// table stream keeps the map its own open wrote.
    async fn open_table_stream<E>(
        &self,
        extractor: &Arc<E>,
        key: &SabrKey,
        fallbacks: &Arc<Mutex<InitFallbacks>>,
        credentials: Option<Credentials>,
        signed_in_first: bool,
        fetched: Option<Streams>,
    ) -> Result<Arc<SabrStream>, SabrServeError>
    where
        E: Extractor + Send + Sync + 'static,
    {
        let extractor = Arc::clone(extractor);
        let video_id = key.video_id.clone();
        let fallbacks = Arc::clone(fallbacks);
        let identity_client = self.identity_client;
        let opened = self
            .table
            .get_or_open(key.clone(), move || async move {
                let id = VideoId::try_new(&video_id).map_err(|_| SabrServeError::Unavailable)?;
                // Fresh on purpose: the SABR inputs are `serde(skip)`
                // fields the cache strips, so only an uncached player
                // response can carry them.
                // The third value: opened as the viewer (signed in).
                let (fresh, identity, signed_in) = match (fetched, signed_in_first, credentials) {
                    // fix-kept-dash: the caller's signed-in answer.
                    (Some(fresh), _, _) => (fresh, extractor::signed_in_player_client(), true),
                    // sabr-web-4: the kept session first.
                    (None, true, Some(credentials)) => {
                        match extractor.streams_with_credentials(&id, &credentials).await {
                            Ok(fresh) => (fresh, extractor::signed_in_player_client(), true),
                            Err(error) => {
                                crate::viewer_streams::signed_in_warning(
                                    &id,
                                    "kept session's fetch for SABR",
                                    &error,
                                );
                                // decisions-f: a guest SABR use keeps the
                                // attestor refreshing (and wakes it).
                                extractor.note_guest_sabr();
                                if extractor.sabr_untrusted() {
                                    return Err(SabrServeError::Unavailable);
                                }
                                (
                                    extractor
                                        .streams_fresh(&id)
                                        .await
                                        .map_err(|_| SabrServeError::Unavailable)?,
                                    identity_client,
                                    false,
                                )
                            }
                        }
                    }
                    (None, _, credentials) => {
                        // decisions-f: a guest SABR use keeps the
                        // attestor refreshing (and wakes it).
                        extractor.note_guest_sabr();
                        match extractor.streams_fresh(&id).await {
                            Ok(fresh) => (fresh, identity_client, false),
                            Err(error) => match credentials {
                                Some(credentials) if error.is_guest_refusal() => (
                                    extractor
                                        .streams_with_credentials(&id, &credentials)
                                        .await
                                        .map_err(|error| {
                                            crate::viewer_streams::signed_in_warning(
                                                &id,
                                                "signed-in SABR retry after a guest wall",
                                                &error,
                                            );
                                            SabrServeError::Unavailable
                                        })?,
                                    // The signed-in answer comes from this client.
                                    extractor::signed_in_player_client(),
                                    true,
                                ),
                                _ => return Err(SabrServeError::Unavailable),
                            },
                        }
                    }
                };
                let live_version = extractor.live_client_version(identity);
                let mut input = sabr_input_with_version(&fresh, identity, live_version.as_deref())
                    .ok_or(SabrServeError::Unavailable)?;
                // web-1: an anonymous session whose token came from
                // botguard re-mints it when YouTube refuses it mid-stream
                // (the signed-in token is bound to the login, not the
                // video, so that path keeps the old behaviour).
                if !signed_in && input.po_token.is_some() {
                    input.po_token_source = Some(Arc::new(
                        crate::sabr_token_source::ExtractorTokenSource::new(
                            Arc::clone(&extractor),
                            id.clone(),
                        ),
                    ));
                }
                let mut transport = HttpSabrTransport::new().with_user_agent(
                    extractor::sabr_client_identity(identity)
                        .user_agent
                        .into_owned(),
                );
                if let Some(headers) = extractor::sabr_browser_headers(identity) {
                    transport = transport.with_browser_headers(headers);
                }
                let stream = SabrStream::open(input, transport, StreamLimits::default())
                    .map(Arc::new)
                    .map_err(|_| SabrServeError::Unavailable)?;
                let fallback_map = init_fallbacks(&fresh);
                // The whole ladder up front: every format's init + index
                // from its plain URL (sabr-ladder-1).
                // Web-client formats are often SABR-only (empty URLs); the
                // plain (IOS/TV, usually cached) answer has URLs for the
                // same files.
                let fresh_urls: HashMap<i32, String> = fallback_map
                    .iter()
                    .map(|(itag, fallback)| (*itag, fallback.url.clone()))
                    .collect();
                // skip-seed-1: a signed-in open makes no guest fetch for
                // these URLs while guests meet the bot check (it would
                // fail after about 5 s); the session's own pushes fill the
                // ladder then. Otherwise the seeds list every format at once.
                let plain = if signed_in && extractor.guest_flagged() {
                    None
                } else {
                    extractor.streams(&id).await.ok()
                };
                let urls = crate::sabr_index_seed::seed_urls(&fresh, &fresh_urls, plain.as_ref());
                let seeds = crate::sabr_index_seed::index_seeds(&fresh, &stream.formats(), &urls);
                crate::sabr_index_seed::seed_stream(&stream, seeds).await;
                if let Ok(mut map) = fallbacks.lock() {
                    *map = fallback_map;
                }
                Ok::<Arc<SabrStream>, SabrServeError>(stream)
            })
            .await
            .map_err(table_error)?;
        Ok(opened)
    }

    /// Mint the sid for `key` (reusing the live one) and bind it.
    fn register(&self, key: &SabrKey, source: &Arc<dyn SabrSegmentSource>) -> String {
        let mut sids = match self.sids.lock() {
            Ok(sids) => sids,
            Err(poisoned) => poisoned.into_inner(),
        };
        let sid = self
            .key_sids
            .lock()
            .ok()
            .and_then(|keys| keys.get(key).cloned())
            .filter(|sid| sids.contains_key(sid))
            .unwrap_or_else(new_sid);
        sids.insert(
            sid.clone(),
            SidEntry {
                source: Arc::clone(source),
                key: key.clone(),
            },
        );
        drop(sids);
        if let Ok(mut keys) = self.key_sids.lock() {
            keys.insert(key.clone(), sid.clone());
        }
        sid
    }

    /// Register `source` for (owner, video) under a fresh sid and return
    /// the sid. Test seam: the fakes it registers never enter the table,
    /// so they expire only through [`SabrSegmentSource::is_idle`].
    pub fn register_fake(
        &self,
        owner: String,
        video_id: &VideoId,
        source: Arc<dyn SabrSegmentSource>,
    ) -> String {
        let key = SabrKey {
            owner,
            video_id: video_id.as_str().to_string(),
        };
        self.register(&key, &source)
    }

    /// Drop idle streams (the table's own sweep) and every sid whose
    /// source has gone idle with them. Returns the number of streams the
    /// table dropped.
    pub fn sweep(&self, now: Instant) -> usize {
        let dropped = self.table.sweep(now);
        let mut sids = match self.sids.lock() {
            Ok(sids) => sids,
            Err(poisoned) => poisoned.into_inner(),
        };
        sids.retain(|_, entry| {
            !entry.source.is_idle(self.limits.idle_timeout, now)
                || self.table.get(&entry.key).is_some()
        });
        if let Ok(mut keys) = self.key_sids.lock() {
            keys.retain(|_, sid| sids.contains_key(sid));
        }
        if let Ok(mut registry) = self.fallbacks.lock() {
            registry.retain(|key, _| self.table.get(key).is_some());
        }
        dropped
    }

    /// Spawn the periodic sweep task. Like the other server jobs (the
    /// cache sweep), the task ends when the server process exits.
    pub fn spawn_sweep(self: &Arc<Self>) {
        let serve = Arc::clone(self);
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(SABR_SWEEP_PERIOD);
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                interval.tick().await;
                serve.sweep(Instant::now());
            }
        });
    }
}

/// Map the table's refusal onto caller-safe errors.
fn table_error<E>(error: SabrTableError<E>) -> SabrServeError {
    match error {
        SabrTableError::TooManyStreams => SabrServeError::TableFull,
        SabrTableError::TooManyForUser => SabrServeError::UserFull,
        SabrTableError::Open(_) => SabrServeError::Unavailable,
    }
}

/// A fresh 32-byte random sid, hex-encoded (from the session-token
/// generator). Never logged.
fn new_sid() -> String {
    match auth::new_token() {
        Ok(token) => token.token,
        // The OS random source failing is not survivable for a sid, but
        // the caller must not be poisoned: an empty sid can never collide
        // (no lookup ever asks for it), so the stream simply stays
        // unreachable instead of panicking the server.
        Err(_) => String::new(),
    }
}

/// Progressive itags (this value or below) are plain MP4/MKV files that
/// a SABR session cannot stream at all: asking for one makes the session
/// wait for segments that will never arrive. Mirrors the `sabrex` and
/// PipePipe cutoff and the crate's net-test constant.
const SABR_MIN_ADAPTIVE_ITAG: i32 = 18;
/// Upper bound on formats a session is asked for, per media kind. The
/// cap is generous on purpose: YouTube pushes the init + segment index
/// only for the formats IT selects (playback start = the LOWEST
/// bitrates of the requested ladder; measured live 2026-12-02 —
/// requesting only the top formats yields media without init and no
/// format-initialization metadata at all), so the list must reach the
/// bottom of the ladder. Formats above the startup pick appear in the
/// manifest only once YouTube pushes them, and the manifest builder
/// only advertises formats the session actually produces, so nothing
/// else stalls (a real player response lists dozens; dozens of selected
/// formats also slow every SABR request — observed 2026-12-01).
const SABR_MAX_REQUESTED_VIDEO_FORMATS: usize = 16;
/// Audio counterpart of [`SABR_MAX_REQUESTED_VIDEO_FORMATS`].
const SABR_MAX_REQUESTED_AUDIO_FORMATS: usize = 5;

/// The adaptive (non-progressive) streams of one media kind, sorted for
/// the SABR request list: video-only ahead of muxed, highest bitrate
/// first, rustypipe's own order inside equal ranks.
fn adaptive_streams(streams: &[PipedStream]) -> Vec<&PipedStream> {
    let mut picked: Vec<&PipedStream> = streams
        .iter()
        .filter(|stream| stream.itag > SABR_MIN_ADAPTIVE_ITAG)
        .collect();
    picked.sort_by(|a, b| {
        if a.video_only != b.video_only {
            return if a.video_only {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Greater
            };
        }
        b.bitrate.cmp(&a.bitrate)
    });
    picked
}

/// The adaptive streams of one media kind a session asks for, at most
/// `cap`, in [`adaptive_streams`] order. Over the cap, the pick goes
/// round-robin over heights (best bitrate first within a height), so the
/// cap drops extra codecs of a rung, never a whole rung: the plain
/// "highest `cap` bitrates" cut 144p and 240p from a 4K ladder, the rungs
/// YouTube starts at and a player switches down to (measured 2026-12-19).
fn requested_streams(streams: &[PipedStream], cap: usize) -> Vec<&PipedStream> {
    let ordered = adaptive_streams(streams);
    if ordered.len() <= cap {
        return ordered;
    }
    let mut by_height: BTreeMap<i32, VecDeque<&PipedStream>> = BTreeMap::new();
    for stream in &ordered {
        by_height
            .entry(stream.height)
            .or_default()
            .push_back(stream);
    }
    let mut picked: Vec<&PipedStream> = Vec::with_capacity(cap);
    while picked.len() < cap {
        let before = picked.len();
        for queue in by_height.values_mut() {
            if picked.len() == cap {
                break;
            }
            if let Some(stream) = queue.pop_front() {
                picked.push(stream);
            }
        }
        if picked.len() == before {
            break;
        }
    }
    ordered
        .into_iter()
        .filter(|stream| picked.iter().any(|kept| std::ptr::eq(*kept, *stream)))
        .collect()
}

/// The audio formats a SABR session may ask for: only the original
/// track when the video also has dubbed ones (the capped request list
/// would otherwise fill up with other languages, and the player could
/// start in one of them). Streams without track information count as
/// original, the same rule as the audio download.
pub(crate) fn original_audio(streams: &[PipedStream]) -> Vec<PipedStream> {
    let original = |stream: &&PipedStream| {
        stream
            .audio_track_type
            .as_deref()
            .is_none_or(|kind| kind.eq_ignore_ascii_case("original"))
    };
    if streams.iter().any(|stream| original(&stream)) {
        streams.iter().filter(original).cloned().collect()
    } else {
        streams.to_vec()
    }
}

/// The id of the original audio track (`"en-US.4"`) when the video has
/// dubbed tracks too; empty otherwise (one track: nothing to choose).
fn original_track_id(streams: &[PipedStream]) -> String {
    let dubbed = streams.iter().any(|stream| {
        stream
            .audio_track_type
            .as_deref()
            .is_some_and(|kind| !kind.eq_ignore_ascii_case("original"))
    });
    if !dubbed {
        return String::new();
    }
    streams
        .iter()
        .find(|stream| {
            stream
                .audio_track_type
                .as_deref()
                .is_some_and(|kind| kind.eq_ignore_ascii_case("original"))
        })
        .and_then(|stream| stream.audio_track_id.clone())
        .unwrap_or_default()
}

/// The SABR start input a fresh player response implies, or `None` when
/// the response carries no SABR URL or no adaptive format at all. Only
/// adaptive formats qualify (progressive ones cannot be SABR-streamed),
/// highest bitrate first, video-only ahead of muxed, and capped — the
/// session is fed the ladder down to the lowest bitrate, because
/// YouTube's initialization pushes go to the formats it picks itself.
pub fn sabr_input_from_streams(
    streams: &Streams,
    client: extractor::SabrPlayerClient,
) -> Option<SabrStartInput> {
    sabr_input_with_version(streams, client, None)
}

/// [`sabr_input_from_streams`] naming `live_version` (the version the
/// player request sent, [`extractor::Extractor::live_client_version`])
/// instead of the hard-coded one. A WEB session also reports the video's
/// capability block (sabr-web-3).
pub fn sabr_input_with_version(
    streams: &Streams,
    client: extractor::SabrPlayerClient,
    live_version: Option<&str>,
) -> Option<SabrStartInput> {
    let url = streams.server_abr_streaming_url.clone()?;
    let video_formats: Vec<SabrFormat> =
        requested_streams(&streams.video_streams, SABR_MAX_REQUESTED_VIDEO_FORMATS)
            .into_iter()
            .filter_map(sabr_format)
            .collect();
    let audio_pool = original_audio(&streams.audio_streams);
    let audio_formats: Vec<SabrFormat> =
        requested_streams(&audio_pool, SABR_MAX_REQUESTED_AUDIO_FORMATS)
            .into_iter()
            .filter_map(sabr_format)
            .collect();
    if video_formats.is_empty() && audio_formats.is_empty() {
        return None;
    }
    Some(SabrStartInput {
        url,
        // The player response may omit the per-video ustreamer config;
        // the session driver then sends an empty one, like PipePipe.
        ustreamer_config: streams
            .video_playback_ustreamer_config
            .clone()
            .unwrap_or_default(),
        video_formats,
        audio_formats,
        identity: sabr_identity(client)
            .with_client_version(live_version.unwrap_or_default())
            .with_media_capabilities(media_capabilities(streams)),
        player_response_context: None,
        // The content PO token minted for this video (botguard only;
        // `None` without it or when minting failed, exactly the old
        // behaviour). The session puts it into streamerContext field 2
        // of every request.
        po_token: streams
            .po_token
            .as_ref()
            .map(|token| sabr::po_token_bytes(token.expose())),
        // Set by the caller that can reach the minter (web-1).
        po_token_source: None,
        audio_track_id: original_track_id(&streams.audio_streams),
        cpn: streams.watch_reports.as_ref().map(|urls| urls.cpn.clone()),
        ad_break_scheduled: streams.ad_break == model::streams::AdBreak::Scheduled,
    })
}

/// The SABR client identity: the Innertube client whose player response
/// carries `serverAbrStreamingUrl` + `videoPlaybackUstreamerConfig`.
/// Without botguard Renard's extraction fetches the player through
/// rustypipe's `player_client_order` (IOS first, botguard explicitly off),
/// so the identity is the IOS client. With botguard the SABR player
/// response comes from the configured web-family client (MWEB or desktop
/// WEB), and the identity follows it — same constants, never a private
/// copy. (See docs/inventory/sabr-wire.md "yt-sabr-4a".)
fn sabr_identity(client: extractor::SabrPlayerClient) -> SabrClientIdentity {
    let client = extractor::sabr_client_identity(client);
    SabrClientIdentity::from_innertube(SabrInnertubeClient {
        client_name: client.client_name,
        client_version: client.client_version,
        os_name: client.os_name,
        os_version: client.os_version,
        device_model: client.device_model,
        user_agent: &client.user_agent,
    })
}

/// The video's capability block (SABR state field 38) from all of its
/// adaptive formats, as the browser derives it.
fn media_capabilities(streams: &Streams) -> MediaCapabilities {
    let formats: Vec<CapabilityFormat<'_>> = streams
        .video_streams
        .iter()
        .chain(&streams.audio_streams)
        .filter(|stream| stream.itag > 0)
        .filter_map(|stream| {
            Some(CapabilityFormat {
                codec: stream.codec.as_deref()?,
                width: stream.width.max(0),
                height: stream.height.max(0),
                fps: stream.fps.max(0),
                bitrate: i64::from(stream.bitrate.max(0)),
            })
        })
        .collect();
    MediaCapabilities::from_formats(&formats)
}

/// The session's format entry for one adaptive stream, or `None` when it
/// has no itag.
fn sabr_format(stream: &PipedStream) -> Option<SabrFormat> {
    (stream.itag > 0).then(|| SabrFormat {
        itag: stream.itag,
        last_modified: stream.last_modified.clone(),
        xtags: stream.xtags.clone().unwrap_or_default(),
        width: stream.width.max(0),
        height: stream.height.max(0),
        bitrate_bits_per_sec: i64::from(stream.bitrate.max(0)),
    })
}

/// One format's way to an init segment when the SABR session never
/// pushes one: a plain range GET of the init byte range against the
/// format's upstream URL (the `StreamError::InitUnavailable` case the
/// stream layer documents).
#[derive(Clone)]
struct InitFallback {
    url: String,
    range: String,
}

/// The init fallbacks of one stream, by itag.
type InitFallbacks = HashMap<i32, InitFallback>;

/// How long one init-segment range GET may take.
const SABR_INIT_FETCH_TIMEOUT: Duration = Duration::from_secs(10);

/// The init fallbacks the same player response that produced the SABR
/// format list also implies: for every requested format, the plain
/// upstream URL and the byte range covering its init segment. Formats
/// without a usable URL get no entry (their init then stays unavailable).
/// When the payload carries a content PO token (botguard on, yt-sabr-4a),
/// every fallback URL gets it as an extra `pot=` query parameter.
fn init_fallbacks(streams: &Streams) -> InitFallbacks {
    let pot = streams
        .po_token
        .as_ref()
        .map(|token| format!("pot={}", url_encode_component(token.expose())));
    // The same audio pool the session asks for (dubbed tracks share the
    // original's itags, so the whole list would overwrite its entries).
    let audio_pool = original_audio(&streams.audio_streams);
    let mut fallbacks = InitFallbacks::new();
    let mut record = |stream: &PipedStream| {
        // An empty URL is a SABR-only format: no fallback.
        if let Some(url) = stream.url.clone().filter(|url| !url.is_empty()) {
            let url = match &pot {
                Some(pot) => {
                    let sep = if url.contains('?') { '&' } else { '?' };
                    format!("{url}{sep}{pot}")
                }
                None => url,
            };
            fallbacks.insert(
                stream.itag,
                InitFallback {
                    url,
                    range: format!("{}-{}", stream.init_start, stream.init_end),
                },
            );
        }
    };
    for stream in requested_streams(&streams.video_streams, SABR_MAX_REQUESTED_VIDEO_FORMATS) {
        record(stream);
    }
    for stream in requested_streams(&audio_pool, SABR_MAX_REQUESTED_AUDIO_FORMATS) {
        record(stream);
    }
    fallbacks
}

/// Percent-encode one query-parameter VALUE (unreserved characters
/// kept, everything else `%XX`, UTF-8 bytes). Tokens are normally
/// URL-safe already; this keeps the fallback URL correct whatever the
/// binary returns.
fn url_encode_component(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(char::from(*byte));
            }
            other => encoded.push_str(&format!("%{other:02X}")),
        }
    }
    encoded
}

/// Range-GET one init segment from its plain upstream URL. The URL is a
/// signed upstream address: it is never logged, and failures answer with
/// the same caller-safe error as a missing fallback.
async fn fetch_init_range(fallback: &InitFallback) -> Result<Bytes, StreamError> {
    if !crate::sabr_index_seed::upstream_allowed(&fallback.url) {
        return Err(StreamError::InitUnavailable);
    }
    let response = crate::sabr_index_seed::upstream_client()
        .get(&fallback.url)
        .header(reqwest::header::RANGE, format!("bytes={}", fallback.range))
        .timeout(SABR_INIT_FETCH_TIMEOUT)
        .send()
        .await
        .map_err(|_| StreamError::InitUnavailable)?;
    if !response.status().is_success() {
        return Err(StreamError::InitUnavailable);
    }
    response
        .bytes()
        .await
        .map_err(|_| StreamError::InitUnavailable)
}

/// The adapter that lets the real [`SabrStream`] answer the segment
/// routes through [`SabrSegmentSource`], papering over the documented
/// case of a session that streams media but never pushes the format's
/// init segment: such an init is range-GOT from the plain URL instead
/// (see [`InitFallback`]). `has_init` from this adapter therefore means
/// "the init is reachable", which is what the manifest builder asks.
struct StreamSource {
    stream: Arc<SabrStream>,
    fallbacks: Arc<Mutex<InitFallbacks>>,
    /// Fetched init bytes, so each fallback init is fetched once.
    fetched: Mutex<HashMap<i32, Bytes>>,
    /// The mime types the stream named, by format: every segment answer
    /// needs its format's, and asking the stream copies every format's
    /// whole timeline (one format's file has one mime type, so a named
    /// one is kept; an unnamed one is asked again).
    mime_types: Mutex<HashMap<FormatKey, String>>,
    /// The video, for the one line that says why the stream ended.
    video_id: String,
    /// Set once that line is written: every later request gets the same
    /// error, and one line per request filled the journal (live 12-29).
    end_logged: AtomicBool,
}

impl StreamSource {
    fn new(stream: Arc<SabrStream>, fallbacks: Arc<Mutex<InitFallbacks>>, video_id: &str) -> Self {
        Self {
            stream,
            fallbacks,
            fetched: Mutex::new(HashMap::new()),
            mime_types: Mutex::new(HashMap::new()),
            video_id: video_id.to_owned(),
            end_logged: AtomicBool::new(false),
        }
    }

    /// Passes `result` through, writing the stream-ended line the first
    /// time an error says the stream is over.
    fn noting_end(&self, result: Result<Bytes, StreamError>) -> Result<Bytes, StreamError> {
        if let Err(error) = &result
            && let Some(line) = stream_end_line(&self.end_logged, &self.video_id, error)
        {
            let timestamp = time::OffsetDateTime::now_utc()
                .format(&time::format_description::well_known::Rfc3339)
                .unwrap_or_default();
            eprintln!("{timestamp} WARN {line}");
        }
        result
    }
}

/// The stream-ended log line for `error`, at most once per `logged` flag
/// (sabr-end-log). The video id is public; the detail never carries a
/// URL, token or cookie (see `stream_end_detail`).
fn stream_end_line(logged: &AtomicBool, video_id: &str, error: &StreamError) -> Option<String> {
    let detail = crate::sabr_proxy::stream_end_detail(error)?;
    if logged.swap(true, Ordering::Relaxed) {
        return None;
    }
    Some(format!(
        "sabr: the stream for {video_id} ended ({detail}); its later segments answer 502"
    ))
}

impl SabrSegmentSource for StreamSource {
    fn get_init(
        &self,
        format: &FormatId,
    ) -> Pin<Box<dyn Future<Output = Result<Bytes, StreamError>> + Send + '_>> {
        let stream = Arc::clone(&self.stream);
        let format = format.clone();
        Box::pin(async move {
            match self.noting_end(stream.get_init(&format).await) {
                Ok(bytes) => Ok(bytes),
                Err(StreamError::InitUnavailable) => {
                    if let Some(bytes) = self
                        .fetched
                        .lock()
                        .ok()
                        .and_then(|cache| cache.get(&format.itag).cloned())
                    {
                        return Ok(bytes);
                    }
                    let fallback = self
                        .fallbacks
                        .lock()
                        .ok()
                        .and_then(|fallbacks| fallbacks.get(&format.itag).cloned());
                    let Some(fallback) = fallback else {
                        return Err(StreamError::InitUnavailable);
                    };
                    let bytes = fetch_init_range(&fallback).await?;
                    if let Ok(mut cache) = self.fetched.lock() {
                        cache.insert(format.itag, bytes.clone());
                    }
                    Ok(bytes)
                }
                Err(error) => Err(error),
            }
        })
    }

    fn get_segment(
        &self,
        format: &FormatId,
        sequence: i64,
    ) -> Pin<Box<dyn Future<Output = Result<Bytes, StreamError>> + Send + '_>> {
        let stream = Arc::clone(&self.stream);
        let format = format.clone();
        Box::pin(async move { self.noting_end(stream.get_segment(&format, sequence).await) })
    }

    fn formats(&self) -> Vec<FormatDescription> {
        let fallbacks = self.fallbacks.lock().ok();
        self.stream
            .formats()
            .into_iter()
            .map(|mut format| {
                if !format.has_init {
                    format.has_init = fallbacks
                        .as_ref()
                        .is_some_and(|fallbacks| fallbacks.contains_key(&format.key.itag));
                }
                format
            })
            .collect()
    }

    fn mime_type(&self, key: &FormatKey) -> Option<String> {
        if let Some(mime) = self
            .mime_types
            .lock()
            .ok()
            .and_then(|known| known.get(key).cloned())
        {
            return Some(mime);
        }
        let mime = self
            .stream
            .formats()
            .into_iter()
            .find(|description| description.key == *key)
            .and_then(|description| description.mime_type)?;
        if let Ok(mut known) = self.mime_types.lock() {
            known.insert(key.clone(), mime.clone());
        }
        Some(mime)
    }

    fn is_idle(&self, idle_timeout: Duration, now: Instant) -> bool {
        self.stream.is_idle(idle_timeout, now)
    }

    fn readiness(&self) -> StreamReadiness {
        self.stream.readiness()
    }

    fn server_wait_until(&self) -> Option<tokio::time::Instant> {
        self.stream.server_wait_until()
    }

    fn ad_break_scheduled(&self) -> bool {
        self.stream.ad_break_scheduled()
    }
}

#[cfg(test)]
#[path = "sabr_serve_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "sabr_serve_signed_in_tests.rs"]
mod signed_in_tests;
