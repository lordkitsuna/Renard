//! Random access on top of one SABR session.
//!
//! SABR is a **push** protocol: [`crate::session::SabrSession`] streams
//! segments for the selected formats forward from a player time, and only
//! [`SabrSession::seek`] moves where that window starts. A DASH player,
//! by contrast, asks for "segment N of format X" in any order and may
//! seek freely. This module bridges the two:
//!
//! - [`SabrStream`] owns one session and a pump task that drains it
//!   continuously into a bounded cache of segments and a per-format
//!   timeline (sequence number → start, duration, byte length). The pump
//!   is the only code that reads the session, so all driving is
//!   serialized through it and concurrent callers can never interleave.
//! - [`SabrStream::get_init`] and [`SabrStream::get_segment`] answer
//!   random-access requests from that cache. On a miss they do not drive
//!   the session directly: they ask the session to seek when the policy
//!   below says the push will not reach the target, then wait (bounded by
//!   a timeout) for the pump to deliver.
//! - [`SabrStreamTable`] is the registry the serving layer keeps: a
//!   bounded set of streams per user and in total, with explicit sweep
//!   and close.
//!
//! # Init segments and the timeline
//!
//! Init segments arrive in-band as UMP media marked `isInitializationSegment`
//! in the media header (see `docs/inventory/sabr-wire.md`). A SABR init
//! push carries `init ‖ index`: the container index (MP4 `sidx` or WebM
//! `Cues`, [`crate::segment_index`]) seeds the whole timeline at init
//! time, and media headers fill in rows **as they arrive**; pushed media
//! is matched to its seeded row by stream offset (`anchor_sequence`),
//! since YouTube's own segment numbers live in a different space. A
//! format YouTube never pushes can be seeded from a plain range GET of
//! its `init ‖ index` ([`SabrStream::seed_init_and_index`]). If a server
//! streams media for a format but never sends its init segment, there is
//! nothing this layer can do — the format can only be served by a plain
//! range GET against its init URL (the yt-sabr-3b proxy path) — so
//! [`StreamError::InitUnavailable`] says exactly that.
//!
//! # Seek policy
//!
//! For a requested segment we estimate its start time from the format's
//! last known segment at or before it (`start + (target − seen) ×
//! duration`). With the current delivery position `pos` (the end time of
//! the last segment seen for that format):
//!
//! - the estimate lies **before `pos`**: the push will never rewind, so
//!   seek to the estimate;
//! - the estimate lies **past `pos + forward_drive_limit`**: a true far
//!   seek (a player jump), so seek to the estimate;
//! - otherwise the segment is **past the highest cached segment**: a
//!   *drive*. YouTube streams only around the position we report and
//!   then goes silent (live-measured 2026-12-02), and a position-carrying
//!   `seek` to a forward target is answered like a fresh start, not
//!   "continue from here" (same runs). So instead of seeking we re-post
//!   the next request from our serving frontier, exactly as a playing
//!   client does when its buffer runs dry: the driver abandons the
//!   silent response but keeps the reported position and the buffered
//!   ranges, and YouTube streams the next window from there.
//! - otherwise: the push is already bringing it, just wait.
//!
//! When media has not arrived at all but the index already gives us an
//! estimate, the first demand is a drive from time 0 — the opening push
//! may carry only init and index (measured 2026-12-02).
//!
//! A seek always moves the WHOLE session (all formats at once — that is
//! what the protocol does) and restarts delivery at the target time.
//! Seeks are rate-limited: while a seek for a format is still "in flight"
//! (nothing new has arrived for that format since), no second seek within
//! [`StreamLimits::min_seek_distance`] of the first is issued. Drives are
//! rate-limited the same way: while nothing new has arrived since the
//! last drive, no second drive is issued.

use std::collections::{BTreeMap, HashMap, VecDeque, btree_map};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::Bytes;
use tokio::sync::{Notify, watch};

use crate::messages::{ByteRange, FormatId};
use crate::segment_index::{parse_container_index, ticks_to_ms};
use crate::session::{
    DEFAULT_MAX_ASSEMBLING_BYTES, SabrError as SabrSessionError, SabrItem, SabrPinHandle,
    SabrSegment, SabrSession, SabrStartInput,
};

#[cfg(test)]
#[path = "stream_tests.rs"]
mod stream_tests;

// ── Default limits, all named ────────────────────────────────────────

/// Default cap on media bytes cached per stream. Sized for roughly one
/// 4K-quality buffering window (about 30 s of 2160p AV1); anything older
/// is re-fetched on demand.
pub const DEFAULT_MAX_CACHED_BYTES: usize = 96 * 1024 * 1024;
/// Default cap on one segment's size. Matches the session driver's own
/// `MAX_SEGMENT_DATA_BYTES`; a larger segment is protocol nonsense.
pub const DEFAULT_MAX_SEGMENT_BYTES: usize = 48 * 1024 * 1024;
/// Default budget one `get_*` call spends waiting for the pump. Covers a
/// seek (one extra POST round-trip) plus a few seconds of delivery.
pub const DEFAULT_REQUEST_WAIT: Duration = Duration::from_secs(15);
/// Default idle timeout: a stream nobody requested anything from for this
/// long is swept by [`SabrStreamTable::sweep`].
pub const DEFAULT_IDLE_TIMEOUT: Duration = Duration::from_secs(120);
/// Default: how far past the current position we let the server's push
/// carry us before seeking is worth the extra request.
pub const DEFAULT_FORWARD_DRIVE_LIMIT: Duration = Duration::from_secs(60);
/// Default: closest two seeks into the same format may be, while the
/// first one's effect is still pending.
pub const DEFAULT_MIN_SEEK_DISTANCE: Duration = Duration::from_millis(1_000);
/// Default: maximum number of streams one table holds in total.
pub const DEFAULT_MAX_STREAMS_TOTAL: usize = 16;
/// Default: maximum number of streams one user key may hold.
pub const DEFAULT_MAX_STREAMS_PER_USER: usize = 4;
/// Default: maximum number of streams all guest keys together may hold
/// ([`SabrStreamKey::is_guest`]); the rest of the table stays free for
/// signed-in owners.
pub const DEFAULT_MAX_GUEST_STREAMS: usize = 4;
/// Media segments of a format seen without its init segment before
/// [`StreamError::InitUnavailable`] is reported for it. Two is enough:
/// a server that streams content without an init is not going to send
/// one later in the same run.
const MEDIA_WITHOUT_INIT_BEFORE_UNAVAILABLE: usize = 2;

/// The knobs of one [`SabrStream`] / [`SabrStreamTable`]. All fields are
/// limits this layer enforces, not hints.
#[derive(Debug, Clone)]
pub struct StreamLimits {
    /// Cap on cached media bytes per stream (init segments do not count
    /// and are never evicted).
    pub max_cached_bytes: usize,
    /// Largest single segment this stream will cache.
    pub max_segment_bytes: usize,
    /// Cap on the bytes of all half-received segments together (the
    /// session's assembly buffers); passing it ends the stream as
    /// `SessionFailed(SegmentTooLarge)`. Must be at least
    /// `max_segment_bytes`.
    pub max_assembling_bytes: usize,
    /// How long one `get_init` / `get_segment` call waits before giving
    /// up with [`StreamError::Timeout`].
    pub request_wait: Duration,
    /// How far past the current position we wait for the push instead of
    /// seeking (see the module docs).
    pub forward_drive_limit: Duration,
    /// Minimum distance between two seeks into the same format while the
    /// first is still pending (see the module docs).
    pub min_seek_distance: Duration,
}

impl Default for StreamLimits {
    fn default() -> Self {
        Self {
            max_cached_bytes: DEFAULT_MAX_CACHED_BYTES,
            max_segment_bytes: DEFAULT_MAX_SEGMENT_BYTES,
            max_assembling_bytes: DEFAULT_MAX_ASSEMBLING_BYTES,
            request_wait: DEFAULT_REQUEST_WAIT,
            forward_drive_limit: DEFAULT_FORWARD_DRIVE_LIMIT,
            min_seek_distance: DEFAULT_MIN_SEEK_DISTANCE,
        }
    }
}

impl StreamLimits {
    /// Reject nonsense combinations loudly at construction instead of
    /// livelocking at request time: a segment that can never fit in the
    /// cache would evict itself forever.
    fn validate(&self) -> Result<(), SabrSessionError> {
        if self.max_cached_bytes == 0
            || self.max_segment_bytes == 0
            || self.max_segment_bytes >= self.max_cached_bytes
        {
            return Err(SabrSessionError::InvalidInput(
                "max_segment_bytes must be positive and smaller than max_cached_bytes".to_string(),
            ));
        }
        if self.max_assembling_bytes < self.max_segment_bytes {
            // A segment the cache accepts could never be assembled.
            return Err(SabrSessionError::InvalidInput(
                "max_assembling_bytes must not be smaller than max_segment_bytes".to_string(),
            ));
        }
        if self.request_wait.is_zero() || self.forward_drive_limit.is_zero() {
            return Err(SabrSessionError::InvalidInput(
                "request_wait and forward_drive_limit must not be zero".to_string(),
            ));
        }
        Ok(())
    }
}

// ── Keys and descriptions ────────────────────────────────────────────

/// Cache key for one selected format. Mirrors [`FormatId`] but hashes on
/// `(itag, last_modified)` only — xtags never distinguish two formats of
/// one video, and hashing a `String` per lookup is pointless work.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FormatKey {
    /// The format itag.
    pub itag: i32,
    /// The format's `lastModified` as a number (0 when absent).
    pub last_modified: u64,
}

impl FormatKey {
    /// The key for a wire format id.
    pub fn from_format_id(format: &FormatId) -> Self {
        Self {
            itag: format.itag,
            last_modified: format.last_modified,
        }
    }
}

impl From<FormatKey> for FormatId {
    /// Rebuild a wire format id for fetching by key. `xtags` is empty —
    /// `xtags` never distinguishes formats, so callers can fetch with
    /// just the key.
    fn from(key: FormatKey) -> Self {
        Self {
            itag: key.itag,
            last_modified: key.last_modified,
            xtags: String::new(),
        }
    }
}

impl From<&FormatId> for FormatKey {
    fn from(format: &FormatId) -> Self {
        Self::from_format_id(format)
    }
}

/// One segment boundary known from a media header: what the timeline
/// exposes. `byte_len` is `None` until the segment's data has arrived.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimelineEntry {
    /// The server's segment sequence number.
    pub sequence: i64,
    /// Segment start time, milliseconds.
    pub start_ms: i64,
    /// Segment duration, milliseconds (0 when the server omitted it).
    pub duration_ms: i64,
    /// Segment size in bytes, once received.
    pub byte_len: Option<usize>,
}

/// How far a stream's upstream session got (see [`SabrStream::readiness`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamReadiness {
    /// No answer from YouTube yet.
    Pending,
    /// YouTube delivered a segment or a format announcement.
    Answered,
    /// The session ended (cleanly or with an error).
    Ended,
}

/// What one format of this stream looks like: enough for a manifest
/// builder (yt-sabr-3b) to emit SegmentTemplate/SegmentURL entries.
#[derive(Debug, Clone)]
pub struct FormatDescription {
    /// The format's key (itag + lastModified).
    pub key: FormatKey,
    /// The format's xtags, if any.
    pub xtags: String,
    /// Mime type, once a `FORMAT_INITIALIZATION_METADATA` part named it.
    /// Never observed in the anonymous live session — stay optional.
    pub mime_type: Option<String>,
    /// Nominal bitrate in bits/s, taken from the first media header that
    /// carried one.
    pub bitrate_bps: Option<i64>,
    /// True once the init segment's bytes are cached.
    pub has_init: bool,
    /// The init segment bytes.
    pub init_segment: Option<Bytes>,
    /// Known segment boundaries, ordered by sequence number.
    pub timeline: Vec<TimelineEntry>,
}

/// Why a random-access request cannot be answered. Never contains the
/// session URL, tokens, cookies or segment bytes.
#[derive(Debug, Clone)]
pub enum StreamError {
    /// The format is not one of this stream's selected formats, or the
    /// segment lies past what the server said the format contains (or
    /// the session ended cleanly with the segment never delivered).
    NotFound,
    /// The segment had not arrived when the request's wait budget ran
    /// out. The stream is still usable; the server is just slow.
    Timeout,
    /// The underlying session died. The error says why (and is the
    /// session's own typed error).
    SessionFailed(SabrSessionError),
    /// The session was killed by a protection/attestation signal: this
    /// content cannot be served anonymously; re-extraction with a PO
    /// token (yt-sabr-4) is the caller's decision.
    Protected {
        /// The status code from the wire.
        status: i32,
        /// The server's retry advice.
        max_retries: i32,
    },
    /// The server streamed media for this format but never sent its init
    /// segment. Only a plain range GET against the format's init URL can
    /// supply one (the yt-sabr-3b proxy path); this stream cannot.
    InitUnavailable,
}

impl std::fmt::Display for StreamError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StreamError::NotFound => write!(f, "the requested segment is not available"),
            StreamError::Timeout => write!(f, "the segment did not arrive in time"),
            StreamError::SessionFailed(error) => write!(f, "the SABR session failed: {error}"),
            StreamError::Protected { status, .. } => {
                write!(f, "the stream is protected (status {status})")
            }
            StreamError::InitUnavailable => {
                write!(f, "the server never sent an init segment for this format")
            }
        }
    }
}

impl std::error::Error for StreamError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            StreamError::SessionFailed(error) => Some(error),
            _ => None,
        }
    }
}

// ── Internal state ───────────────────────────────────────────────────

/// One cached media segment (never an init segment).
struct CachedSegment {
    data: Bytes,
}

/// What the timeline knows about one segment.
struct TimelineRow {
    start_ms: i64,
    duration_ms: i64,
    /// The size callers see: `None` once the segment is evicted.
    byte_len: Option<usize>,
    /// The segment's size in the format's byte stream (from the index or
    /// the delivered bytes). Never cleared by eviction: the anchor walk
    /// needs it, and the size of an evicted segment does not change.
    stream_len: Option<usize>,
}

/// Everything the pump maintains for one format.
struct FormatState {
    xtags: String,
    mime_type: Option<String>,
    bitrate_bps: Option<i64>,
    init: Option<Bytes>,
    segments: BTreeMap<i64, CachedSegment>,
    timeline: BTreeMap<i64, TimelineRow>,
    /// Media (non-init) segments delivered without the init having ever
    /// arrived — the [`StreamError::InitUnavailable`] trigger.
    media_without_init: usize,
    end_time_ms: Option<i64>,
    end_segment_num: Option<i64>,
    /// Init segment byte range inside the format's byte stream, from
    /// `FORMAT_INITIALIZATION_METADATA`.
    init_segment_range: Option<ByteRange>,
    /// Segment-index byte range that follows the init, from
    /// `FORMAT_INITIALIZATION_METADATA`.
    index_range: Option<ByteRange>,
    /// The target of the seek still waiting to show effect, if any.
    pending_seek_ms: Option<i64>,
    /// Segment count when that seek was issued (to detect "no effect").
    pending_seek_seen: usize,
    /// Segment count when the last drive was issued: while nothing new
    /// has arrived since, further drives are suppressed.
    pending_drive_seen: Option<usize>,
    /// Stream offset where this format's media (the bytes the `sidx`
    /// counts) starts: the init push length. `None` until the push.
    media_base_bytes: Option<i64>,
    /// Anchored media segments: `stream offset -> our sequence`, in
    /// ascending offset order (see `anchor_sequence`).
    anchored_bytes: Vec<(i64, i64)>,
}

impl FormatState {
    fn new(xtags: String) -> Self {
        Self {
            xtags,
            mime_type: None,
            bitrate_bps: None,
            init: None,
            segments: BTreeMap::new(),
            timeline: BTreeMap::new(),
            media_without_init: 0,
            end_time_ms: None,
            end_segment_num: None,
            init_segment_range: None,
            index_range: None,
            pending_seek_ms: None,
            pending_seek_seen: 0,
            pending_drive_seen: None,
            media_base_bytes: None,
            anchored_bytes: Vec::new(),
        }
    }

    /// End time (ms) of the latest segment actually **received** for
    /// this format, if any. Timeline rows pre-seeded from the index
    /// must not count: they describe the whole file, so the last row
    /// would sit at the end of the media and make every uncached
    /// segment look "behind the player" (which used to trigger a seek
    /// for every first fetch, live-measured 2026-12-02).
    fn position_ms(&self) -> Option<i64> {
        let (sequence, _) = self.segments.iter().next_back()?;
        let row = self.timeline.get(sequence)?;
        // The server's varints: saturate rather than overflow.
        Some(row.start_ms.saturating_add(row.duration_ms))
    }

    /// Estimated start time (ms) of `sequence`, derived from the last
    /// known segment at or before it — or, when the target lies before
    /// everything known, from the earliest known segment extrapolating
    /// backwards. `None` when nothing is known or the anchor duration
    /// is zero.
    fn estimate_start_ms(&self, sequence: i64) -> Option<i64> {
        let (&seen_seq, row) = self
            .timeline
            .range(..=sequence)
            .next_back()
            .or_else(|| self.timeline.iter().next())?;
        if row.duration_ms <= 0 {
            return None;
        }
        let steps = sequence.checked_sub(seen_seq)?;
        row.start_ms
            .checked_add(row.duration_ms.checked_mul(steps)?)
    }
}

/// The stream's mutable state, shared between the pump task and callers.
struct Shared {
    limits: StreamLimits,
    /// Format order as selected at open (video formats, then audio).
    order: Vec<FormatKey>,
    formats: HashMap<FormatKey, FormatState>,
    /// Cached media bytes (init segments excluded, by policy).
    cached_bytes: usize,
    /// Least-recently-served first: `(format, sequence)`. Init segments
    /// never appear here, so they are never evicted.
    lru: VecDeque<(FormatKey, i64)>,
    /// Set once the pump's session has ended; `None` means a clean end.
    terminal: Option<Option<SabrSessionError>>,
    /// Wall time of the last caller request (idle accounting).
    last_request: tokio::time::Instant,
    /// True once the session delivered anything itself (a segment or a
    /// format announcement); seeded inits do not count.
    answered: bool,
}

// ── The stream ───────────────────────────────────────────────────────

/// One video's random-access SABR stream: the caller-facing half of the
/// push-to-random-access bridge described in the module docs. Cheap to
/// clone-share behind an `Arc`; dropping every handle stops the driver.
pub struct SabrStream {
    shared: Arc<Mutex<Shared>>,
    /// STREAM_PROTECTION_STATUS (58) values seen by the session the pump
    /// owns: values only, evidence for callers (never logged here).
    protection_statuses: Arc<std::sync::Mutex<Vec<i32>>>,
    /// When the wait the server last announced ends (wait tickets).
    server_wait: crate::session::ServerWait,
    /// Whether the player response scheduled an ad (see
    /// [`SabrStartInput::ad_break_scheduled`]).
    ad_break_scheduled: bool,
    /// Steering handles for the session the pump owns: close and seek
    /// requests reach the driver through the pump, which is the only
    /// code that touches the session.
    controls: Arc<Controls>,
    /// Wake-up for every waiter, fired by the pump on each delivery.
    notify: Arc<Notify>,
}

impl std::fmt::Debug for SabrStream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Formats and cached sizes only — never segment data, never the
        // session URL.
        let shared = crate::lock_or_recover(&self.shared);
        f.debug_struct("SabrStream")
            .field("formats", &shared.order.len())
            .field("cached_bytes", &shared.cached_bytes)
            .field("ended", &shared.terminal.is_some())
            .finish_non_exhaustive()
    }
}

/// The sender halves of the two control channels. Dropping the last one
/// (every `SabrStream` handle gone) stops the session driver; the pump
/// may already be gone, so every send ignores errors.
struct Controls {
    /// Pins the session's active formats to what callers request.
    pins: SabrPinHandle,
    close_tx: watch::Sender<()>,
    seek_tx: watch::Sender<i64>,
    drive_tx: watch::Sender<DriveSignal>,
}

/// One forward re-drive request on the drive watch.
#[derive(Debug, Clone, Copy, Default)]
struct DriveSignal {
    /// Bumped on every signal, so the pump sees each one.
    count: u64,
    /// Where the re-posted request reports the player: the demanded
    /// segment's start, or `None` for the serving frontier.
    target_ms: Option<i64>,
}

impl Controls {
    fn send_seek(&self, milliseconds: i64) {
        let _ = self.seek_tx.send(milliseconds);
    }

    /// Signal one forward re-drive: a fresh request reporting
    /// `target_ms` as the position (`None`: the serving frontier).
    fn send_drive(&self, target_ms: Option<i64>) {
        let count = self.drive_tx.borrow().count.wrapping_add(1);
        let _ = self.drive_tx.send(DriveSignal { count, target_ms });
    }
}

impl Drop for Controls {
    fn drop(&mut self) {
        // The pump may already be gone; nobody listening is fine.
        let _ = self.close_tx.send(());
    }
}

impl SabrStream {
    /// Start a SABR session for one video and wrap it for random access.
    /// Must run inside a tokio runtime (it spawns the pump task). The
    /// input is the caller's — build it from a FRESH, uncached player
    /// response (see [`SabrStartInput`]).
    pub fn open<T>(
        input: SabrStartInput,
        transport: T,
        limits: StreamLimits,
    ) -> Result<Self, StreamError>
    where
        T: crate::transport::SabrTransport + Send + Sync + 'static,
    {
        limits.validate().map_err(StreamError::SessionFailed)?;
        // The format list is needed before the session swallows `input`.
        let mut order = Vec::new();
        let mut formats = HashMap::new();
        for format in input.video_formats.iter().chain(input.audio_formats.iter()) {
            let key = FormatKey {
                itag: format.itag,
                last_modified: format
                    .last_modified
                    .as_deref()
                    .and_then(|s| s.parse::<u64>().ok())
                    .unwrap_or(0),
            };
            if formats.contains_key(&key) {
                continue;
            }
            order.push(key.clone());
            formats.insert(key, FormatState::new(format.xtags.clone()));
        }
        let ad_break_scheduled = input.ad_break_scheduled;
        let session =
            SabrSession::start_with_assembly_cap(input, transport, limits.max_assembling_bytes)
                .map_err(StreamError::SessionFailed)?;
        let (close_tx, close_rx) = watch::channel(());
        let (seek_tx, seek_rx) = watch::channel::<i64>(0);
        let (drive_tx, drive_rx) = watch::channel(DriveSignal::default());
        let notify = Arc::new(Notify::new());
        let shared = Arc::new(Mutex::new(Shared {
            limits,
            order,
            formats,
            cached_bytes: 0,
            lru: VecDeque::new(),
            terminal: None,
            last_request: tokio::time::Instant::now(),
            answered: false,
        }));
        let protection_statuses = session.protection_status_handle();
        let server_wait = session.server_wait_handle();
        let pins = session.pin_handle();
        tokio::spawn(run_pump(
            session,
            Arc::clone(&shared),
            Arc::clone(&notify),
            close_rx,
            seek_rx,
            drive_rx,
        ));
        Ok(Self {
            shared,
            protection_statuses,
            server_wait,
            ad_break_scheduled,
            controls: Arc::new(Controls {
                pins,
                close_tx,
                seek_tx,
                drive_tx,
            }),
            notify,
        })
    }

    /// Every `STREAM_PROTECTION_STATUS` (part 58) status value seen by
    /// the underlying session, in the order seen — evidence only, values
    /// only. A repeated `2` or a `3` is the PO-token wall.
    pub fn protection_status_values(&self) -> Vec<i32> {
        crate::lock_or_recover(&self.protection_statuses).clone()
    }

    /// Whether the player response this stream was opened from scheduled
    /// an ad (`adSlots`): its first wait is then the ad break.
    pub fn ad_break_scheduled(&self) -> bool {
        self.ad_break_scheduled
    }

    /// When the wait YouTube announced before it pushes more media ends,
    /// while that is still ahead; `None` otherwise. Callers waiting for a
    /// first answer stretch their own deadlines past it: googlevideo
    /// hands out 4–24 s waits before the first media (2026-12-24).
    pub fn server_wait_until(&self) -> Option<tokio::time::Instant> {
        let until = (*crate::lock_or_recover(&self.server_wait))?;
        (until > tokio::time::Instant::now()).then_some(until)
    }

    /// `deadline`, moved past an announced server wait: a request that
    /// started waiting before (or during) the wait gets its full
    /// `request_wait` once the wait is over.
    fn stretched(&self, deadline: tokio::time::Instant) -> tokio::time::Instant {
        let request_wait = crate::lock_or_recover(&self.shared).limits.request_wait;
        match self.server_wait_until() {
            Some(until) => deadline.max(until + request_wait),
            None => deadline,
        }
    }

    /// The selected formats with everything seen about them so far, in
    /// selection order (video formats first). Snapshot: cheap clone, no
    /// lock held afterwards.
    pub fn formats(&self) -> Vec<FormatDescription> {
        let shared = crate::lock_or_recover(&self.shared);
        shared
            .order
            .iter()
            .map(|key| {
                let state = &shared.formats[key];
                FormatDescription {
                    key: key.clone(),
                    xtags: state.xtags.clone(),
                    mime_type: state.mime_type.clone(),
                    bitrate_bps: state.bitrate_bps,
                    has_init: state.init.is_some(),
                    init_segment: state.init.clone(),
                    timeline: state
                        .timeline
                        .iter()
                        .map(|(sequence, row)| TimelineEntry {
                            sequence: *sequence,
                            start_ms: row.start_ms,
                            duration_ms: row.duration_ms,
                            byte_len: row.byte_len,
                        })
                        .collect(),
                }
            })
            .collect()
    }

    /// The format's init segment bytes, waiting for the pump to receive
    /// them (see the module docs for the `InitUnavailable` case).
    pub async fn get_init(&self, format: &FormatId) -> Result<Bytes, StreamError> {
        // A player fetches the init of the representation it is about to
        // play: pin it before the first playback request goes out.
        self.controls.pins.pin(format);
        self.wait_for(|state| init_lookup(state, format)).await
    }

    /// Segment `sequence` of `format`, waiting for the pump to receive
    /// it and asking for a seek when the push will not reach it (see the
    /// module docs).
    pub async fn get_segment(
        &self,
        format: &FormatId,
        sequence: i64,
    ) -> Result<Bytes, StreamError> {
        // The format a player asks segments of is the one it plays: pin it,
        // so the next request asks YouTube for this format (yt-sabr-4d).
        self.controls.pins.pin(format);
        self.wait_for(move |state| segment_lookup(state, format, sequence))
            .await
    }

    /// Seed one format from its init and container index fetched outside
    /// the session (a plain range GET of `init ‖ index`, the first
    /// `init_len` bytes being the init): the init is stored and the whole
    /// timeline seeded exactly as if YouTube had pushed the init, so the
    /// manifest can list formats YouTube never pushes on its own. A format
    /// the stream does not know, one that already has its init, or bytes
    /// that do not hold `init_len` are left alone.
    pub fn seed_init_and_index(&self, format: &FormatId, init_and_index: Bytes, init_len: usize) {
        if init_len == 0 || init_len > init_and_index.len() {
            return;
        }
        let key = FormatKey::from_format_id(format);
        {
            let Ok(mut shared) = self.shared.lock() else {
                return;
            };
            let Some(state) = shared.formats.get_mut(&key) else {
                return;
            };
            if state.init.is_some() {
                return;
            }
            seed_timeline_from_index(state, &init_and_index);
            state.media_base_bytes = i64::try_from(init_and_index.len()).ok();
            state.init = Some(init_and_index.slice(..init_len));
        }
        self.notify.notify_waiters();
    }

    /// How far the upstream session got: [`StreamReadiness::Ended`] once
    /// it finished (cleanly or not), [`StreamReadiness::Answered`] once it
    /// delivered anything itself, else [`StreamReadiness::Pending`].
    /// Seeded inits never count as an answer: a session YouTube refuses
    /// (e.g. a protected stream) must not look ready.
    pub fn readiness(&self) -> StreamReadiness {
        let Ok(shared) = self.shared.lock() else {
            return StreamReadiness::Ended;
        };
        if shared.terminal.is_some() {
            StreamReadiness::Ended
        } else if shared.answered {
            StreamReadiness::Answered
        } else {
            StreamReadiness::Pending
        }
    }

    /// Wall time of the most recent caller request; the table uses this
    /// for idle expiry.
    fn last_request(&self) -> tokio::time::Instant {
        let shared = crate::lock_or_recover(&self.shared);
        shared.last_request
    }

    /// True when no caller asked anything of this stream for at least
    /// `idle_timeout` as seen from `now`. The table sweeps with its own
    /// [`TableLimits::idle_timeout`].
    pub fn is_idle(&self, idle_timeout: Duration, now: tokio::time::Instant) -> bool {
        now.checked_duration_since(self.last_request())
            .is_none_or(|idle| idle >= idle_timeout)
    }

    /// Stop the underlying session. Idempotent; the pump then records a
    /// clean end and in-flight waiters get `NotFound`.
    pub fn close(&self) {
        self.controls.close_tx.send(()).ok();
    }

    /// The request loop shared by `get_init` and `get_segment`: run
    /// `probe` under the lock; on a miss it may name a seek target, which
    /// is applied to the session outside the lock; then wait for the
    /// pump's next wake-up and probe again, until the wait budget runs
    /// out. `Notify`'s permit logic (future enabled before the first
    /// probe) makes wake-ups race-free: none is ever lost.
    async fn wait_for(
        &self,
        mut probe: impl FnMut(&mut Shared) -> Lookup,
    ) -> Result<Bytes, StreamError> {
        let mut deadline = {
            let mut shared = crate::lock_or_recover(&self.shared);
            shared.last_request = tokio::time::Instant::now();
            tokio::time::Instant::now() + shared.limits.request_wait
        };
        let waiter = self.notify.notified();
        tokio::pin! {
            let waiter = waiter;
        }
        waiter.as_mut().enable();
        loop {
            let demand = {
                let mut shared = crate::lock_or_recover(&self.shared);
                shared.last_request = tokio::time::Instant::now();
                match probe(&mut shared) {
                    Lookup::Found(bytes) => return Ok(bytes),
                    Lookup::Fatal(error) => return Err(error),
                    Lookup::Awaiting { demand } => demand,
                }
            };
            match demand {
                // Deliberately outside the lock: `watch::send` never
                // blocks, and the pump's driver reacts on its own task.
                Some(Demand::Seek(milliseconds)) => self.controls.send_seek(milliseconds),
                Some(Demand::Drive(target_ms)) => self.controls.send_drive(target_ms),
                None => {}
            }
            deadline = self.stretched(deadline);
            let now = tokio::time::Instant::now();
            if now >= deadline {
                return Err(StreamError::Timeout);
            }
            if tokio::time::timeout(deadline - now, waiter.as_mut())
                .await
                .is_err()
            {
                // A wait announced while we slept moves the deadline:
                // keep waiting instead of giving up.
                if self.stretched(deadline) > deadline {
                    continue;
                }
                // One last probe: the wake-up and the deadline can race.
                let mut shared = crate::lock_or_recover(&self.shared);
                return match probe(&mut shared) {
                    Lookup::Found(bytes) => Ok(bytes),
                    Lookup::Fatal(error) => Err(error),
                    Lookup::Awaiting { .. } => Err(StreamError::Timeout),
                };
            }
            // A completed `Notified` stays ready forever: re-arm a fresh
            // one (enabled before the next probe, so no wake-up is lost),
            // or every later await returns at once and this loop spins
            // until the deadline, starving the pump and session tasks on
            // the same thread (yt-sabr-4d live runs, 2026-12-06).
            waiter.set(self.notify.notified());
            waiter.as_mut().enable();
        }
    }
}

// ── Request-side lookups (run under the stream lock) ─────────────────

/// What a waiting probe asks the driver to do about the miss.
enum Demand {
    /// Restart delivery at the given time (a player position change).
    Seek(i64),
    /// Re-post the next request, keeping the buffer report (a playing
    /// client asking for more): from the demanded segment's start time
    /// when known, else from the serving frontier (the cold start).
    Drive(Option<i64>),
}

/// The one-shot answer of a `wait_for` probe.
enum Lookup {
    /// The bytes are cached; done.
    Found(Bytes),
    /// No waiting can help: report this error now.
    Fatal(StreamError),
    /// Still waiting. `demand` optionally asks the driver to act (at
    /// most one demand per probe; the pump applies it to the session).
    Awaiting { demand: Option<Demand> },
}

/// Map a dead session's terminal cause onto a caller-facing error.
fn terminal_error(terminal: &Option<Option<SabrSessionError>>) -> Option<StreamError> {
    match terminal {
        None => None,
        Some(None) => Some(StreamError::NotFound),
        Some(Some(SabrSessionError::Protection {
            status,
            max_retries,
        })) => Some(StreamError::Protected {
            status: *status,
            max_retries: *max_retries,
        }),
        Some(Some(other)) => Some(StreamError::SessionFailed(other.clone())),
    }
}

/// `get_init` probe: cached init, or why it will not arrive.
fn init_lookup(shared: &mut Shared, format: &FormatId) -> Lookup {
    let key = FormatKey::from_format_id(format);
    let Some(state) = shared.formats.get(&key) else {
        return Lookup::Fatal(StreamError::NotFound);
    };
    if let Some(init) = &state.init {
        return Lookup::Found(init.clone());
    }
    // Any session terminal outranks the init bookkeeping: a failed or
    // closed session explains the missing init better than "the server
    // will not send one"; protection maps through `terminal_error` too.
    if let Some(error) = terminal_error(&shared.terminal) {
        return Lookup::Fatal(error);
    }
    if state.media_without_init >= MEDIA_WITHOUT_INIT_BEFORE_UNAVAILABLE {
        // Media is flowing without an init: the server will not send one
        // here; only an init-URL range GET (yt-sabr-3b) can.
        return Lookup::Fatal(StreamError::InitUnavailable);
    }
    Lookup::Awaiting { demand: None }
}

/// `get_segment` probe: cached segment, or waiting with an optional seek
/// request per the module-doc policy.
fn segment_lookup(shared: &mut Shared, format: &FormatId, sequence: i64) -> Lookup {
    let key = FormatKey::from_format_id(format);
    if let Some(data) = shared
        .formats
        .get(&key)
        .and_then(|state| state.segments.get(&sequence))
        .map(|cached| cached.data.clone())
    {
        // LRU touch: served most recently, so evicted last.
        let entry = (key, sequence);
        if let Some(at) = shared.lru.iter().position(|e| *e == entry) {
            shared.lru.remove(at);
        }
        shared.lru.push_back(entry);
        return Lookup::Found(data);
    }
    // The session's media frontier: the latest segment end any format
    // received, which is where a drive re-posts from.
    let session_position_ms = shared
        .formats
        .values()
        .filter_map(FormatState::position_ms)
        .max();
    let forward_limit_ms =
        i64::try_from(shared.limits.forward_drive_limit.as_millis()).unwrap_or(i64::MAX);
    let Some(state) = shared.formats.get_mut(&key) else {
        return Lookup::Fatal(StreamError::NotFound);
    };
    if let Some(error) = terminal_error(&shared.terminal) {
        return Lookup::Fatal(error);
    }
    if sequence < 0 {
        return Lookup::Fatal(StreamError::NotFound);
    }
    if let Some(end) = state.end_segment_num
        && sequence > end
    {
        return Lookup::Fatal(StreamError::NotFound);
    }

    // Decide what the driver should do to make this segment arrive.
    // Without any timeline knowledge we can only wait: the session
    // starts at time 0 and the push must deliver the first headers
    // before any estimate is possible.
    //
    // Measured live 2026-12-02: YouTube streams a window around the
    // position we report and then goes silent, and a forward `seek` is
    // answered like a fresh start rather than "continue from here". So
    // a backward or far-forward demand seeks (a player position jump),
    // while any other miss past the cache is DEMANDED with a drive: a
    // fresh request from our serving frontier, keeping the buffer
    // report, exactly as a playing client asks for its next window.
    let estimate_ms = state.estimate_start_ms(sequence);
    let position_ms = state.position_ms();
    let last_cached = state.segments.keys().next_back().copied();
    let beyond_cache = !last_cached.is_some_and(|last| sequence <= last);
    let mut demand = None;
    let seek = match (estimate_ms, position_ms) {
        // A position is known only once media arrived, so the no-
        // position arm is the cold start: the opening push may have
        // carried just init and index, and only a request from time 0
        // asks for media.
        (Some(estimate), Some(position)) => {
            let far_forward = estimate > position.saturating_add(forward_limit_ms);
            estimate < position || far_forward
        }
        // A format with no media of its own yet (a quality switch, or a
        // new viewer of a reused session) is judged against the session's
        // frontier: a drive would re-post from there, so a segment behind
        // it or far ahead of it needs a seek (measured 2026-12-19: a
        // second viewing drove from the video's end and hung). With no
        // media anywhere this is the cold start, which drives from 0.
        (Some(estimate), None) => session_position_ms.is_some_and(|position| {
            estimate < position || estimate > position.saturating_add(forward_limit_ms)
        }),
        (None, _) => return Lookup::Awaiting { demand: None },
    };
    if seek {
        let target = estimate_ms.unwrap_or(0).max(0);
        let min_seek_ms = shared
            .limits
            .min_seek_distance
            .as_millis()
            .min(u128::from(u64::MAX)) as u64;
        // Rate limit: while an earlier seek's effect is pending (no
        // new segment for this format since), do not spam a second
        // seek close to the first one.
        let suppressed = state.pending_seek_ms.is_some_and(|previous| {
            state.segments.len() == state.pending_seek_seen
                && previous.abs_diff(target) < min_seek_ms
        });
        if !suppressed {
            state.pending_seek_ms = Some(target);
            state.pending_seek_seen = state.segments.len();
            demand = Some(Demand::Seek(target));
        }
    } else if beyond_cache || position_ms.is_none() {
        // Rate limit: while the last drive has shown no effect (no new
        // segment for this format since), do not spam a second drive.
        let suppressed = state
            .pending_drive_seen
            .is_some_and(|seen| state.segments.len() == seen);
        if !suppressed {
            state.pending_drive_seen = Some(state.segments.len());
            // Re-post from the serving frontier, or from the demanded
            // segment when that lies behind it: the frontier may have run
            // far ahead on another format (measured 2026-12-19: it sat at
            // the video's end after a quality switch, and a re-post from
            // there never brought the segment). A demand ahead of the
            // frontier still re-posts from the frontier (no gap, 3b2b).
            // The cold start (no media anywhere) keeps the plain re-post.
            let target_ms = match (session_position_ms, estimate_ms) {
                (Some(frontier), Some(start)) => Some(start.min(frontier).max(0)),
                _ => None,
            };
            demand = Some(Demand::Drive(target_ms));
        }
    }
    Lookup::Awaiting { demand }
}

// ── The pump task ────────────────────────────────────────────────────

/// Drain the session into the shared cache until the session ends or the
/// stream is closed. The only reader of the session, hence the only
/// place that drives or seeks it; everything else waits on `notify`.
async fn run_pump(
    mut session: SabrSession,
    shared: Arc<Mutex<Shared>>,
    notify: Arc<Notify>,
    mut close_rx: watch::Receiver<()>,
    mut seek_rx: watch::Receiver<i64>,
    mut drive_rx: watch::Receiver<DriveSignal>,
) {
    loop {
        tokio::select! {
            changed = close_rx.changed() => {
                // Explicit `close()` or every stream handle dropped.
                let _ = changed;
                break;
            }
            changed = seek_rx.changed() => {
                if changed.is_err() {
                    break; // seek sender (same Controls) dropped
                }
                let milliseconds = *seek_rx.borrow_and_update();
                session.seek(milliseconds);
            }
            changed = drive_rx.changed() => {
                if changed.is_err() {
                    break; // drive sender (same Controls) dropped
                }
                let target_ms = drive_rx.borrow_and_update().target_ms;
                match target_ms {
                    Some(milliseconds) => session.drive_from(milliseconds),
                    None => session.drive(),
                }
            }
            item = session.next_item() => match item {
                // Queue closed: the driver is gone. Its EndOfStream item
                // is lost when the queue was full as it ended, so keep the
                // cause it recorded instead of reporting a clean end.
                None => {
                    let reason = session.terminal_error();
                    finish(&shared, &notify, reason);
                    session.request_close();
                    drop(session); // stops the driver task
                    return;
                }
                Some(SabrItem::Segment(segment)) => {
                    if !deliver(&shared, &notify, segment) {
                        break; // oversized segment: stream ended
                    }
                }
                Some(SabrItem::FormatInitialization(meta)) => {
                    record_format_initialization(&shared, &notify, meta);
                }
                Some(SabrItem::EndOfStream) => {
                    let reason = session.terminal_error();
                    finish(&shared, &notify, reason);
                    session.request_close();
                    drop(session); // stops the driver task
                    return;
                }
            },
        }
    }
    // Closed by the caller or dropped: a clean end from the stream's
    // point of view — waiters learn there is nothing (more) coming.
    session.request_close();
    drop(session); // stops the driver task
    finish(&shared, &notify, None);
}

/// Cache one delivered segment. Returns false when the stream had to
/// end because the segment was oversized.
fn deliver(shared: &Arc<Mutex<Shared>>, notify: &Arc<Notify>, segment: SabrSegment) -> bool {
    let mut shared = crate::lock_or_recover(shared);
    shared.answered = true;
    let key = FormatKey::from_format_id(&segment.format);
    if !shared.formats.contains_key(&key) {
        // Media for a format we never selected: a server oddity; ignore.
        return true;
    }
    if segment.data.len() > shared.limits.max_segment_bytes {
        // Our cache cannot hold this; treat it like the session's own
        // oversized-segment rule so callers see a typed failure.
        if shared.terminal.is_none() {
            shared.terminal = Some(Some(SabrSessionError::SegmentTooLarge));
        }
        drop(shared);
        notify.notify_waiters();
        return false;
    }
    // `(sequence, new bytes, replaced bytes)` for the cache bookkeeping
    // that has to happen after the format borrow ends (replaced: `None`
    // when the sequence was not cached); `None` for an init segment or
    // an ignored part.
    let mut cached_media: Option<(i64, usize, Option<usize>)> = None;
    if let Some(state) = shared.formats.get_mut(&key) {
        if let Some(bitrate) = segment.bitrate_bps
            && state.bitrate_bps.is_none()
        {
            state.bitrate_bps = Some(bitrate);
        }
        if segment.is_initialization {
            // Init segments are never in the LRU and never counted
            // against the cache cap: small, mandatory, irreplaceable.
            // A SABR init push carries `init ‖ index`: seed the whole
            // timeline from the container index (a top-level walk finds
            // it wherever it sits), then keep only the init bytes for
            // callers, so the manifest is complete before any media.
            seed_timeline_from_index(state, &segment.data);
            let push_len = i64::try_from(segment.data.len()).ok();
            let (init, _index_bytes) = split_init_push(segment.data, state.init_segment_range);
            state.media_base_bytes = push_len;
            state.init = Some(init);
        } else {
            if state.init.is_none() {
                state.media_without_init += 1;
            }
            // YouTube's pushed media carries its own sequence numbers,
            // which live in a different space than the 1..N rows seeded
            // from the index push (measured 2026-12-02: pushes arrived
            // under numbers far past the index). With an init push in
            // hand, the media header's stream offset identifies the
            // segment exactly, so anchor by bytes; otherwise fall back
            // to the server's number, or to the next one when it is
            // missing.
            let anchored = match (state.media_base_bytes, segment.start_byte_range) {
                (Some(base), offset) if offset > 0 => {
                    anchor_sequence(state, offset.saturating_sub(base))
                }
                _ => None,
            };
            let sequence = match anchored {
                Some(number) => number,
                None => match segment.sequence_number {
                    Some(number) => i64::from(number),
                    None => state.timeline.keys().next_back().map_or(0, |last| last + 1),
                },
            };
            let byte_len = segment.data.len();
            let replaced = state
                .segments
                .insert(sequence, CachedSegment { data: segment.data });
            match state.timeline.entry(sequence) {
                // An anchored row was pre-filled from the index and its
                // byte length feeds later anchor walks: keep it (a row the
                // index left unsized learns it here). A segment cached
                // again after an eviction is visible again.
                btree_map::Entry::Occupied(mut slot) => {
                    let row = slot.get_mut();
                    let len = *row.stream_len.get_or_insert(byte_len);
                    if row.byte_len.is_none() {
                        row.byte_len = Some(len);
                    }
                }
                btree_map::Entry::Vacant(slot) => {
                    slot.insert(TimelineRow {
                        start_ms: segment.start_ms,
                        duration_ms: segment.duration_ms,
                        byte_len: Some(byte_len),
                        stream_len: Some(byte_len),
                    });
                }
            }
            if state.pending_seek_ms.is_some() && state.segments.len() != state.pending_seek_seen {
                // The seek (or the push) moved the format on: allow a
                // new seek for a distant target again.
                state.pending_seek_ms = None;
            }
            cached_media = Some((sequence, byte_len, replaced.map(|old| old.data.len())));
        }
    }
    if let Some((sequence, byte_len, replaced)) = cached_media {
        shared.cached_bytes = shared.cached_bytes + byte_len - replaced.unwrap_or(0);
        let entry = (key, sequence);
        if replaced.is_some()
            && let Some(at) = shared.lru.iter().position(|e| *e == entry)
        {
            // A resent segment replaces its entry: a server resending one
            // segment over and over must not grow the LRU without bound.
            shared.lru.remove(at);
        }
        shared.lru.push_back(entry);
        evict_to_cap(&mut shared);
    }
    drop(shared);
    notify.notify_waiters();
    true
}

/// Map a media segment's byte offset (relative to the start of the
/// media the index push describes) onto its seeded timeline row, and
/// remember the anchor so following segments chain from it. YouTube
/// numbers its pushed segments in a private space; the stream offsets
/// in the media headers are the reliable identity (measured live
/// 2026-12-02: offsets run contiguous behind the init push). Returns
/// `None` when no seeded row can host the offset (e.g. an unknown row
/// after a row of unknown size), and the caller falls back.
fn anchor_sequence(state: &mut FormatState, offset: i64) -> Option<i64> {
    // Continue an established chain: the first anchor at or before
    // this offset, then the rows above it.
    let mut previous: Option<(i64, i64)> = None;
    for &(anchor_offset, sequence) in &state.anchored_bytes {
        if anchor_offset > offset {
            break;
        }
        previous = Some((anchor_offset, sequence));
    }
    let sequence = match previous {
        Some((anchor_offset, anchor_seq)) => {
            let mut sequence = anchor_seq;
            let mut cursor = anchor_offset;
            while cursor < offset {
                let row_len = state.timeline.get(&sequence)?.stream_len?;
                cursor = cursor.saturating_add(i64::try_from(row_len).unwrap_or(i64::MAX));
                sequence = sequence.checked_add(1)?;
            }
            sequence
        }
        None => {
            // First media of the format: locate the seeded row whose
            // cumulative byte range contains the offset.
            let mut start = 0i64;
            let mut found: Option<i64> = None;
            for (&sequence, row) in &state.timeline {
                let len = i64::try_from(row.stream_len?).unwrap_or(i64::MAX);
                if offset < start.saturating_add(len) {
                    found = Some(sequence);
                    break;
                }
                start = start.saturating_add(len);
            }
            found?
        }
    };
    // Keep the list in offset order (a backward seek anchors below
    // earlier anchors) and one entry per offset (a resent segment).
    if let Err(at) = state
        .anchored_bytes
        .binary_search_by_key(&offset, |&(anchor_offset, _)| anchor_offset)
    {
        state.anchored_bytes.insert(at, (offset, sequence));
    }
    Some(sequence)
}

/// Split an init push into the init bytes and the index bytes after
/// them, using the FIM's init range when it fits (`None` index part
/// when the push is just the init or the range does not apply).
fn split_init_push(data: Bytes, init_range: Option<ByteRange>) -> (Bytes, Option<Bytes>) {
    if let Some(range) = init_range
        && range.start == 0
        && range.end >= 0
    {
        let end = (range.end as usize) + 1;
        if end < data.len() {
            return (data.slice(..end), Some(data.slice(end..)));
        }
    }
    (data, None)
}

/// Pre-fill a format's timeline from the container index (MP4 `sidx` /
/// WebM Cues) carried by its init push: every following segment's size
/// and duration is known at init time. Sequence numbers start at 1 (0
/// is the init push); rows of segments already cached are left alone,
/// and later media headers overwrite seeded rows with measured values
/// anyway.
fn seed_timeline_from_index(state: &mut FormatState, push_bytes: &[u8]) {
    let Some(index) = parse_container_index(push_bytes) else {
        return;
    };
    let mut cumulative_ticks = 0u64;
    for (offset, entry) in index.entries.iter().enumerate() {
        let sequence = i64::try_from(offset).unwrap_or(i64::MAX) + 1;
        let start_ms = ticks_to_ms(cumulative_ticks, index.timescale, false);
        let duration_ms = ticks_to_ms(entry.duration_ticks, index.timescale, true);
        cumulative_ticks = cumulative_ticks.saturating_add(entry.duration_ticks);
        if state.segments.contains_key(&sequence) {
            continue; // measured rows win over seeded ones
        }
        let size = entry
            .size_bytes
            .map(|size| usize::try_from(size).unwrap_or(usize::MAX));
        state.timeline.insert(
            sequence,
            TimelineRow {
                start_ms,
                duration_ms,
                byte_len: size,
                stream_len: size,
            },
        );
    }
}

/// Evict least-recently-served media segments until the cache fits the
/// cap. Timeline rows stay (they are metadata and the seek estimates
/// need them), and so does each row's stream length (the anchor walk
/// needs it); init segments are not in the LRU, so never evicted.
fn evict_to_cap(shared: &mut Shared) {
    while shared.cached_bytes > shared.limits.max_cached_bytes {
        let Some((format, sequence)) = shared.lru.pop_front() else {
            break; // nothing left to evict (should not happen)
        };
        let Some(state) = shared.formats.get_mut(&format) else {
            continue;
        };
        if let Some(evicted) = state.segments.remove(&sequence) {
            shared.cached_bytes -= evicted.data.len();
            if let Some(row) = state.timeline.get_mut(&sequence) {
                row.byte_len = None;
            }
        }
    }
}

/// Store `FORMAT_INITIALIZATION_METADATA` for a format (mime, end of
/// stream). Unknown formats are ignored; the part may name a format we
/// did not select.
fn record_format_initialization(
    shared: &Arc<Mutex<Shared>>,
    notify: &Arc<Notify>,
    meta: crate::messages::FormatInitializationMetadata,
) {
    let mut shared = crate::lock_or_recover(shared);
    shared.answered = true;
    if let Some(format) = &meta.format {
        let key = FormatKey::from_format_id(format);
        if let Some(state) = shared.formats.get_mut(&key) {
            if !meta.mime_type.is_empty() {
                state.mime_type = Some(meta.mime_type);
            }
            state.end_time_ms = meta.end_time_ms;
            state.end_segment_num = meta.end_segment_num;
            state.init_segment_range = meta.init_segment_range;
            state.index_range = meta.index_range;
        }
    }
    drop(shared);
    notify.notify_waiters();
}

/// Record the session's end (clean or with a cause) and wake waiters.
/// The first terminal cause sticks.
fn finish(shared: &Arc<Mutex<Shared>>, notify: &Arc<Notify>, reason: Option<SabrSessionError>) {
    let mut shared = crate::lock_or_recover(shared);
    if shared.terminal.is_none() {
        shared.terminal = Some(reason);
    }
    drop(shared);
    notify.notify_waiters();
}

// ── The stream table ─────────────────────────────────────────────────

/// Keys of [`SabrStreamTable`]: something that identifies one
/// (user, video) stream and knows its owner (the user) for the per-user
/// cap.
pub trait SabrStreamKey: Clone + Eq + std::hash::Hash + Send + Sync + 'static {
    /// The user half of this key, as hashable as the key itself.
    type Owner: Clone + Eq + std::hash::Hash;
    /// The owner this stream belongs to.
    fn owner(&self) -> Self::Owner;

    /// Whether this key belongs to a guest (no signed-in user): guest keys
    /// together hold at most [`TableLimits::max_guest_streams`].
    fn is_guest(&self) -> bool {
        false
    }
}

/// The registry limits: how many streams a table may hold, per owner and
/// in total, and when an untouched stream is swept.
#[derive(Debug, Clone)]
pub struct TableLimits {
    /// Maximum number of streams the whole table holds.
    pub max_streams_total: usize,
    /// Maximum number of streams one owner may hold.
    pub max_streams_per_user: usize,
    /// Maximum number of streams all guest keys together may hold; a guest
    /// past it is refused like a full table.
    pub max_guest_streams: usize,
    /// A stream no one requested anything from for this long is swept.
    pub idle_timeout: Duration,
}

impl Default for TableLimits {
    fn default() -> Self {
        Self {
            max_streams_total: DEFAULT_MAX_STREAMS_TOTAL,
            max_streams_per_user: DEFAULT_MAX_STREAMS_PER_USER,
            max_guest_streams: DEFAULT_MAX_GUEST_STREAMS,
            idle_timeout: DEFAULT_IDLE_TIMEOUT,
        }
    }
}

/// Why [`SabrStreamTable::get_or_open`] refused to open a stream.
#[derive(Debug, Clone)]
pub enum SabrTableError<E> {
    /// The table already holds the configured maximum of streams.
    TooManyStreams,
    /// This owner already holds the configured maximum of streams.
    TooManyForUser,
    /// Opening the stream failed; the cause is the caller's own error.
    Open(E),
}

impl<E: std::fmt::Display> std::fmt::Display for SabrTableError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SabrTableError::TooManyStreams => write!(f, "the stream table is full"),
            SabrTableError::TooManyForUser => {
                write!(f, "this user already has too many open streams")
            }
            SabrTableError::Open(error) => write!(f, "opening the stream failed: {error}"),
        }
    }
}

impl<E: std::fmt::Debug + std::error::Error> std::error::Error for SabrTableError<E> {}

/// A stream slot that is currently being opened: the per-key mutex every
/// concurrent opener of this key shares, so the factory runs once.
#[derive(Clone)]
struct Opening(Arc<tokio::sync::Mutex<()>>);

/// Why the table refused a NEW key before any stream was opened (the
/// generic error type only the full `get_or_open` outcome needs).
enum TableRejection {
    TooManyStreams,
    TooManyForUser,
}

/// The registry of live [`SabrStream`]s the serving layer (yt-sabr-3b)
/// keeps: bounded total and per-owner, single-flight opening, explicit
/// sweep and close. No HTTP here; the keys are the caller's types.
pub struct SabrStreamTable<K: SabrStreamKey> {
    limits: TableLimits,
    inner: Mutex<TableInner<K>>,
}

struct TableInner<K: SabrStreamKey> {
    streams: HashMap<K, Arc<SabrStream>>,
    opening: HashMap<K, Opening>,
}

/// How many of `keys` belong to guests.
fn guest_count<'k, K: SabrStreamKey>(keys: impl Iterator<Item = &'k K>) -> usize {
    keys.filter(|key| key.is_guest()).count()
}

/// Removes `key`'s opening entry when it is still `gate` (a later opener
/// may have replaced it).
fn release_gate<K: SabrStreamKey>(inner: &mut TableInner<K>, key: &K, gate: &Opening) {
    if inner
        .opening
        .get(key)
        .is_some_and(|other| Arc::ptr_eq(&other.0, &gate.0))
    {
        inner.opening.remove(key);
    }
}

impl<K: SabrStreamKey> std::fmt::Debug for SabrStreamTable<K> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let inner = crate::lock_or_recover(&self.inner);
        f.debug_struct("SabrStreamTable")
            .field("streams", &inner.streams.len())
            .field("opening", &inner.opening.len())
            .finish_non_exhaustive()
    }
}

impl<K: SabrStreamKey> SabrStreamTable<K> {
    /// An empty table with the given limits.
    pub fn new(limits: TableLimits) -> Self {
        Self {
            limits,
            inner: Mutex::new(TableInner {
                streams: HashMap::new(),
                opening: HashMap::new(),
            }),
        }
    }

    /// Number of live streams.
    pub fn len(&self) -> usize {
        let inner = crate::lock_or_recover(&self.inner);
        inner.streams.len()
    }

    /// Whether the table holds no streams.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The live stream for `key`, without opening anything.
    pub fn get(&self, key: &K) -> Option<Arc<SabrStream>> {
        let inner = crate::lock_or_recover(&self.inner);
        inner.streams.get(key).cloned()
    }

    /// The live stream for `key`, opening one with `factory` when the
    /// table has none or only an ended one. Concurrent calls for the same key never open two
    /// streams: the first caller runs the factory while the others wait
    /// on its gate, then share the result (or the failure, in which case
    /// a later call may retry).
    pub async fn get_or_open<F, Fut, E>(
        &self,
        key: K,
        factory: F,
    ) -> Result<Arc<SabrStream>, SabrTableError<E>>
    where
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = Result<Arc<SabrStream>, E>>,
    {
        let gate = match self.gate_and_check(&key) {
            Ok(gate) => gate,
            Err(TableRejection::TooManyStreams) => return Err(SabrTableError::TooManyStreams),
            Err(TableRejection::TooManyForUser) => return Err(SabrTableError::TooManyForUser),
        };
        let opening = gate.0.lock().await;
        {
            let mut inner = self.lock_inner();
            if let Some(stream) = inner.streams.get(&key) {
                // web-4: a session that ended (YouTube refused it, or it
                // failed) can serve nothing more; handing it to the next
                // viewer made every new play of the video stall at once.
                if stream.readiness() != StreamReadiness::Ended {
                    let stream = Arc::clone(stream);
                    release_gate(&mut inner, &key, &gate);
                    return Ok(stream);
                }
                inner.streams.remove(&key);
            }
        }
        match factory().await {
            Ok(stream) => {
                let mut inner = self.lock_inner();
                // The world, or this owner's share, may have filled up
                // while this factory ran. Either way the opening entry
                // goes, or it would skip the checks (and count against
                // the owner) forever.
                let owner = key.owner();
                let full = inner.streams.len() >= self.limits.max_streams_total
                    || (key.is_guest()
                        && guest_count(inner.streams.keys()) >= self.limits.max_guest_streams);
                let owner_full = inner
                    .streams
                    .keys()
                    .filter(|existing| existing.owner() == owner)
                    .count()
                    >= self.limits.max_streams_per_user;
                if full || owner_full {
                    release_gate(&mut inner, &key, &gate);
                    drop(opening);
                    return Err(if full {
                        SabrTableError::TooManyStreams
                    } else {
                        SabrTableError::TooManyForUser
                    });
                }
                // fix-table-race: only this open's own gate; a later open
                // of the key may hold one by now.
                release_gate(&mut inner, &key, &gate);
                inner.streams.insert(key, Arc::clone(&stream));
                drop(opening);
                Ok(stream)
            }
            Err(error) => {
                let mut inner = self.lock_inner();
                release_gate(&mut inner, &key, &gate);
                drop(opening);
                Err(SabrTableError::Open(error))
            }
        }
    }

    /// Drop the stream for `key` (its driver stops when the last handle
    /// is gone). True when a stream was registered.
    pub fn close(&self, key: &K) -> bool {
        let mut inner = self.lock_inner();
        inner.opening.remove(key);
        inner.streams.remove(key).is_some()
    }

    /// Sweep every stream nobody requested anything from for
    /// [`TableLimits::idle_timeout`] (measured from `now`); returns how
    /// many were dropped. The serving layer calls this from a job loop.
    pub fn sweep(&self, now: tokio::time::Instant) -> usize {
        let mut swept = 0;
        let mut inner = self.lock_inner();
        inner.streams.retain(|_, stream| {
            let idle = stream.is_idle(self.limits.idle_timeout, now);
            if idle {
                swept += 1;
            }
            !idle
        });
        swept
    }

    /// The shared per-key opening gate, after the capacity checks a new
    /// key must pass. An already-present key never sees the limits.
    fn gate_and_check(&self, key: &K) -> Result<Opening, TableRejection> {
        let mut inner = self.lock_inner();
        if inner.streams.contains_key(key) || inner.opening.contains_key(key) {
            if let Some(gate) = inner.opening.get(key) {
                return Ok(gate.clone());
            }
            let gate = Opening(Arc::new(tokio::sync::Mutex::new(())));
            // fix-table-race: an ended stream is about to be replaced. The
            // gate is shared so a caller arriving meanwhile waits for that
            // open instead of running its own (two extractions, two
            // upstream sessions, and the second overwriting the first).
            // A live stream needs no shared gate: the re-check in
            // `get_or_open` returns it.
            if inner
                .streams
                .get(key)
                .is_some_and(|stream| stream.readiness() == StreamReadiness::Ended)
            {
                inner.opening.insert(key.clone(), gate.clone());
            }
            return Ok(gate);
        }
        if inner.streams.len() >= self.limits.max_streams_total {
            return Err(TableRejection::TooManyStreams);
        }
        // decisions-d: guests share a smaller part of the table, so one
        // outsider's networks cannot take every slot from the members.
        if key.is_guest()
            && guest_count(inner.streams.keys())
                + guest_count(
                    inner
                        .opening
                        .keys()
                        .filter(|opening| !inner.streams.contains_key(opening)),
                )
                >= self.limits.max_guest_streams
        {
            return Err(TableRejection::TooManyStreams);
        }
        let owner = key.owner();
        let owned = inner
            .streams
            .keys()
            .filter(|existing| existing.owner() == owner)
            .count()
            + inner
                .opening
                .keys()
                .filter(|existing| existing.owner() == owner)
                .count();
        if owned >= self.limits.max_streams_per_user {
            return Err(TableRejection::TooManyForUser);
        }
        let gate = Opening(Arc::new(tokio::sync::Mutex::new(())));
        inner.opening.insert(key.clone(), gate.clone());
        Ok(gate)
    }

    fn lock_inner(&self) -> std::sync::MutexGuard<'_, TableInner<K>> {
        crate::lock_or_recover(&self.inner)
    }
}
