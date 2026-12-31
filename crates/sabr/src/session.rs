//! The SABR session driver: keep a live SABR stream flowing as segments.
//!
//! [`SabrSession`] takes the data from a player response — the streaming
//! URL, the `videoPlaybackUstreamerConfig`, the selected formats — and
//! drives the protocol described in `docs/research/yt-auth-sabr.md` §2:
//! POST a request, read the returned UMP stream, emit media segments to
//! the consumer, follow server redirects, honour backoff policies, and
//! restart on demand. The driver runs in its own tokio task; the consumer
//! pulls [`SabrItem`]s with [`SabrSession::next_item`] and steers with
//! [`SabrSession::seek`].
//!
//! ## Input must come from a fresh player response
//!
//! The fields of [`SabrStartInput`] (`server_abr_streaming_url`,
//! `video_playback_ustreamer_config` in `model::streams`) are `serde(skip)`
//! on the cached stream list: they survive only in the live player
//! response. Callers must build this input from a freshly extracted
//! (uncached) player response, never from a cached `Streams` value. The
//! signed URL also expires quickly, so "fresh" means *just now*.
//!
//! ## This module does not log secrets
//!
//! The streaming URL embeds a signed token; the ustreamer config and the
//! playback cookie are session credentials. None of them appear in any
//! error, `Debug` output or log line this module produces. Types that hold
//! them carry hand-written `Debug` impls that print lengths only.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

#[cfg(test)]
#[path = "session_tests.rs"]
pub(crate) mod session_tests;

use base64::Engine as _;
use futures_util::StreamExt;
use tokio::sync::mpsc;
use tokio::sync::watch;

use crate::browser_state::{BrowserAbrState, ManualSelection, MediaCapabilities, RequestStage};
use crate::messages::{
    self, CONTEXT_WRITE_POLICY_KEEP_EXISTING, ClientAbrState, ClientInfo, DecodedPart, FormatId,
    FormatInitializationMetadata, ProtectionState, StreamerContext, VISIBILITY_VISIBLE,
    VideoPlaybackAbrRequest, classify,
};
use crate::proto::ProtoError;
use crate::transport::{
    ACCEPT_CONTENT_TYPE, SabrQuery, SabrTransport, TransportError, USTREAMER_CONTENT_TYPE,
};
use crate::ump::{UmpError, UmpReader};

/// When the wait a server announced (a NEXT_REQUEST_POLICY backoff, the
/// "wait ticket" googlevideo hands out before it pushes media, measured
/// at 4–24 s on 2026-12-24) ends; `None` until one was announced. Shared
/// with the stream layer so its waiters stretch past the announced wait
/// instead of failing at their own deadline.
pub(crate) type ServerWait = Arc<std::sync::Mutex<Option<tokio::time::Instant>>>;

/// The cells the driver shares with the session handle.
struct SharedCells {
    protection_statuses: Arc<std::sync::Mutex<Vec<i32>>>,
    server_wait: ServerWait,
}

/// What the driver task starts with besides the input and the transport.
struct DriverSetup {
    cells: SharedCells,
    pins: SabrPinHandle,
    /// See [`SabrSession::start_with_assembly_cap`].
    max_assembling_bytes: usize,
}

// ── Limits, all named ────────────────────────────────────────────────

/// How many redirect-without-media responses in a row are a loop. Real
/// rotation interleaves media; this only fires on a pathological server.
const MAX_CONSECUTIVE_REDIRECTS_WITHOUT_MEDIA: u32 = 3;
/// The longest backoff the server may ask us to wait, in milliseconds.
const MAX_BACKOFF_MS: i64 = 30_000;

/// Lowest resolution height reported in the playback ABR state (f21):
/// the reference client never reports below 360 when a video format is
/// active.
const MIN_REPORTED_RESOLUTION_HEIGHT: i32 = 360;
/// Enabled track mode (f40): audio only.
const TRACK_MODE_AUDIO_ONLY: i32 = 1;
/// Enabled track mode (f40): video only.
const TRACK_MODE_VIDEO_ONLY: i32 = 2;
/// Consecutive empty media parts before the stream is declared stalled.
const MAX_CONSECUTIVE_EMPTY_MEDIA: u32 = 3;
/// One assembled segment larger than this is protocol nonsense or a hostile
/// server; end the session. 2160p AV1 (401) reached 11.45 MB a segment
/// live and passed 16 MiB later in the same video, which ended every
/// session there; 48 MiB is about 73 Mbit/s over a 5.24 s segment.
const MAX_SEGMENT_DATA_BYTES: usize = 48 * 1024 * 1024;
/// Default cap on the bytes of all half-received segments of one session
/// together. Media part headers carry a one-byte id, so a hostile server
/// can keep 256 segments open at once: without this cap that is up to
/// 256 x [`MAX_SEGMENT_DATA_BYTES`] (4 GiB) per session. Real traffic
/// has one segment per pushed format open at a time (video and audio,
/// briefly a third during a quality ramp; `docs/inventory/sabr-wire.md`,
/// "Partial segments"), and real ones stay far below the per-segment
/// cap, so two maximal segments is ample headroom.
pub const DEFAULT_MAX_ASSEMBLING_BYTES: usize = 2 * MAX_SEGMENT_DATA_BYTES;
/// Items buffered for the consumer before the driver feels backpressure.
const MAX_QUEUED_ITEMS: usize = 64;
/// Protection status values kept as evidence per session (about one per
/// answer in real traffic); a server repeating the part stops being
/// recorded here instead of growing the record without bound.
const MAX_RECORDED_PROTECTION_STATUSES: usize = 1024;
/// Distinct part types counted for diagnostics (YouTube uses a few
/// dozen); past this, new types are no longer added to the table.
const MAX_OBSERVED_PART_TYPES: usize = 256;

/// Empty answers in a row after which the driver parks until the consumer
/// steers (see `run_driver`).
const MAX_EMPTY_ANSWERS_BEFORE_PARKING: u32 = 3;

/// Network failures in a row (no media in between) the driver re-posts
/// through before the session fails: a dropped connection or a body that
/// went silent is not the end of the stream, but one such error ended the
/// session and every later segment answered 502 (live 2026-12-19).
const MAX_TRANSPORT_RETRIES: u32 = 3;

/// The wait before transport retry `attempt` (1-based).
const TRANSPORT_RETRY_STEP: std::time::Duration = std::time::Duration::from_millis(500);

/// Transport error kinds worth a retry: the connection or the body failed.
/// A refused host (not googlevideo, `host`) is handled like an unreachable
/// one: retried a few times, then the session ends; nothing is ever sent
/// to it. An HTTP status (e.g. an expired URL) stays fatal.
const RETRYABLE_TRANSPORT_KINDS: [&str; 4] = ["request", "body", "read-timeout", "host"];

/// A drive waits while the current response is still delivering: it
/// abandons the response only after this long without a chunk. Cutting
/// a response mid-segment makes YouTube resend that segment from its
/// start on the next request, so an eager drive yields about one segment
/// per request (yt-sabr-4d live runs, 2026-12-06).
const DRIVE_QUIET: std::time::Duration = std::time::Duration::from_millis(500);

// ── Content playback nonce ───────────────────────────────────────────

/// Length of the generated content playback nonce.
const NONCE_LENGTH: usize = 16;
/// Alphabet used for the nonce (URL-safe characters, no padding).
const NONCE_ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// Generate a content playback nonce: 16 URL-safe characters, mixed from
/// the clock, the process id and a monotonic counter through
/// xorshift64*. Not a security value — it only groups requests to one
/// playback session, so a cheap PRNG is right here.
///
/// The `rustypipe` crate has an equivalent generator but keeps it
/// private (`mod util`), so the SABR crate owns its own copy.
fn new_content_playback_nonce() -> String {
    use std::sync::atomic::AtomicU64;
    use std::sync::atomic::Ordering;

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    let clock = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let pid = std::process::id() as u64;
    let count = COUNTER.fetch_add(1, Ordering::Relaxed);
    let mut state = (clock ^ (pid << 32) ^ (count << 1)).max(1);

    let mut out = String::with_capacity(NONCE_LENGTH);
    for _ in 0..NONCE_LENGTH {
        state ^= state >> 12;
        state ^= state << 9;
        state ^= state >> 7;
        let mixed = state.wrapping_mul(0x2545_F491_4F6C_DD1D);
        let index = (mixed % NONCE_ALPHABET.len() as u64) as usize;
        let byte = NONCE_ALPHABET[index];
        let letter = char::from(byte);
        out.push(letter);
    }
    out
}

// ── Public input types ───────────────────────────────────────────────

/// The Innertube client identity a SABR session presents.
///
/// `client_name` is the numeric `clientName` value of the Innertube
/// client enum: WEB 1, MWEB 2, ANDROID 3, IOS 5 (verified against the
/// reference client's published SABR request documentation — it runs
/// SABR as MWEB with client id 2 — and consistent with the Innertube
/// protocol; see docs/inventory/sabr-wire.md).
///
/// The identity MUST be the identity of the Innertube client whose
/// player response seeded the session: a session echoes that response's
/// ustreamer config, so client values from a different client are
/// inconsistent. Build it with [`SabrClientIdentity::from_innertube`]
/// from that client's constants (Renard: `extractor::sabr_client_identity`),
/// never from a private copy.
#[derive(Debug, Clone)]
pub struct SabrClientIdentity {
    client_info: ClientInfo,
    user_agent: String,
    /// sabr-web-3: the desktop WEB client sends the browser's request
    /// layout ([`crate::browser_state`]); `None` for every other client.
    browser: Option<MediaCapabilities>,
}

/// One Innertube client's identity values, the input to
/// [`SabrClientIdentity::from_innertube`]. Each string mirrors exactly
/// what that client's player request sends; empty means send nothing.
#[derive(Debug, Clone)]
pub struct SabrInnertubeClient<'a> {
    /// Numeric `clientName` (WEB 1, MWEB 2, ANDROID 3, IOS 5; 0 sends nothing).
    pub client_name: i32,
    /// Client version string.
    pub client_version: &'a str,
    /// OS name (`"iPhone"` for IOS; empty when the client sends none).
    pub os_name: &'a str,
    /// OS version string (empty when the client sends none).
    pub os_version: &'a str,
    /// Device model (empty when the client sends none).
    pub device_model: &'a str,
    /// The user agent this client type sends, used on SABR requests.
    pub user_agent: &'a str,
}

impl SabrClientIdentity {
    /// The identity of an Innertube client. SABR sessions report `hl`
    /// `"en"`: Renard's extraction runs with the default en/US
    /// localization and the SABR `ClientInfo` carries no country field
    /// (verified: googlevideo 5.0.1 `streamer_context.proto`).
    ///
    /// The desktop WEB client (1) presents itself like the browser
    /// (sabr-web-3, capture 2026-12-24): `hl` `"en_US"`, the OS name of
    /// its X11 user agent, and the browser's player state.
    pub fn from_innertube(client: SabrInnertubeClient<'_>) -> Self {
        if client.client_name == WEB_CLIENT_NAME {
            let mut identity = Self::from_innertube(SabrInnertubeClient {
                client_name: 0,
                ..client
            });
            identity.client_info.client_name = WEB_CLIENT_NAME;
            identity.client_info.hl = "en_US".to_string();
            if identity.client_info.os_name.is_empty() {
                identity.client_info.os_name = "X11".to_string();
            }
            identity.browser = Some(MediaCapabilities::default());
            return identity;
        }
        Self {
            browser: None,
            client_info: ClientInfo {
                hl: "en".to_string(),
                // The Innertube context sends no deviceMake for the app
                // clients we run; do not invent one.
                device_make: String::new(),
                device_model: client.device_model.to_string(),
                client_name: client.client_name,
                client_version: client.client_version.to_string(),
                os_name: client.os_name.to_string(),
                os_version: client.os_version.to_string(),
            },
            user_agent: client.user_agent.to_string(),
        }
    }

    /// The client info these fields map to.
    fn to_client_info(&self) -> ClientInfo {
        self.client_info.clone()
    }

    /// The video's capability block for the browser layout (state field
    /// 38); ignored by an identity that does not send that layout.
    #[must_use]
    pub fn with_media_capabilities(mut self, capabilities: MediaCapabilities) -> Self {
        if let Some(browser) = self.browser.as_mut() {
            *browser = capabilities;
        }
        self
    }

    /// The client version to name instead of the hard-coded one: the
    /// live version the player request sent (sabr-web-3). Empty keeps it.
    #[must_use]
    pub fn with_client_version(mut self, version: &str) -> Self {
        if !version.is_empty() {
            self.client_info.client_version = version.to_string();
        }
        self
    }

    /// Whether this identity sends the browser's request layout.
    pub fn is_browser(&self) -> bool {
        self.browser.is_some()
    }

    /// The user agent this identity's client sends (for the transport).
    pub fn user_agent(&self) -> &str {
        &self.user_agent
    }
}

/// The numeric WEB `clientName`: the client whose sessions send the
/// browser's request layout.
const WEB_CLIENT_NAME: i32 = 1;

/// The browser layout's per-session clock (sabr-web-3).
#[derive(Debug, Clone)]
struct BrowserClock {
    capabilities: MediaCapabilities,
    opened: std::time::Instant,
    last_seek: std::time::Instant,
    /// When the pinned video format last changed, and its resolution
    /// class: reported as the viewer's quality pick.
    manual: Option<(std::time::Instant, i32)>,
    /// How long the last request waited for its response headers.
    latency_ms: Option<i64>,
}

impl BrowserClock {
    fn new(capabilities: MediaCapabilities) -> Self {
        let now = std::time::Instant::now();
        Self {
            capabilities,
            opened: now,
            last_seek: now,
            manual: None,
            latency_ms: None,
        }
    }
}

/// Fills the browser part of a request's player state: the viewport,
/// bandwidth and track types on every request (the browser sends them on
/// its first one too), the clock, and `stage`.
fn browser_state(
    state: &mut ClientAbrState,
    clock: &BrowserClock,
    vars: &DriverVars,
    stage: RequestStage,
) {
    let millis = |since: std::time::Instant| since.elapsed().as_millis() as i64;
    state.viewport_width = vars.viewport_width;
    state.viewport_height = vars.viewport_height;
    state.bandwidth_estimate = vars.bandwidth_estimate();
    if state.enabled_track_types == 0 {
        state.enabled_track_types = TRACK_MODE_AUDIO_ONLY | TRACK_MODE_VIDEO_ONLY;
    }
    let since_seek_ms = millis(clock.last_seek);
    state.browser = Some(BrowserAbrState {
        since_seek_ms,
        elapsed_ms: millis(clock.opened),
        // Renard's only viewer actions on a session are seeks.
        since_action_ms: since_seek_ms,
        // The viewport is the active format's size: a large player.
        small_player: vars.viewport_width.max(vars.viewport_height) <= 640,
        capabilities: clock.capabilities.clone(),
        stage,
        latency_ms: clock.latency_ms,
        manual: clock.manual.map(|(at, resolution)| ManualSelection {
            since_ms: millis(at),
            resolution,
        }),
    });
}

/// One format selected for this session. Mirrors [`FormatId`]; `None`
/// `last_modified` becomes 0 on the wire.
#[derive(Debug, Clone)]
pub struct SabrFormat {
    /// The format itag.
    pub itag: i32,
    /// The format's `lastModified` value, as the string from the player
    /// response.
    pub last_modified: Option<String>,
    /// The format's xtags, if any.
    pub xtags: String,
    /// Format width in px (0 when unknown; video formats only). Reported
    /// in the playback ABR state (field 18).
    pub width: i32,
    /// Format height in px (0 when unknown; video formats only). Reported
    /// in the playback ABR state (fields 19 and 21).
    pub height: i32,
    /// Format bitrate in bits/s (0 when unknown), summed into the
    /// fallback bandwidth estimate.
    pub bitrate_bits_per_sec: i64,
}

impl SabrFormat {
    /// The wire `FormatId` for this format.
    fn to_format_id(&self) -> FormatId {
        FormatId {
            itag: self.itag,
            last_modified: self
                .last_modified
                .as_deref()
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0),
            xtags: self.xtags.clone(),
        }
    }
}

/// Everything a SABR session needs to start. See the module docs: this
/// must be built from a **fresh, uncached** player response — the URL and
/// config fields are `serde(skip)` on the cached stream list and expire
/// quickly.
pub struct SabrStartInput {
    /// The SABR streaming endpoint URL (signed; treated as a credential).
    pub url: String,
    /// The base64url `videoPlaybackUstreamerConfig` (a credential).
    pub ustreamer_config: String,
    /// Video formats to select, in priority order.
    pub video_formats: Vec<SabrFormat>,
    /// Audio formats to select, in priority order.
    pub audio_formats: Vec<SabrFormat>,
    /// The client identity to present.
    pub identity: SabrClientIdentity,
    /// An opaque player response blob to echo back, if one was provided.
    pub player_response_context: Option<Vec<u8>>,
    /// A PO token to include, if the caller has one. Never logged.
    pub po_token: Option<Vec<u8>>,
    /// Mints a new token when the server answers protection status 2 or 3
    /// (web-1). Without one, those statuses end the session.
    pub po_token_source: Option<Arc<dyn crate::po_token_refresh::PoTokenSource>>,
    /// The audio track the player wants (`"en-US.4"`): sent as the
    /// player state's audio track id. Empty lets YouTube choose, and on a
    /// video with auto-dubs it chose a dub (seen 2026-12-22: Bangla).
    pub audio_track_id: String,
    /// The playback nonce to use (yt-watch-reports: the one the viewer's
    /// playback reports carry); `None` makes a fresh one.
    pub cpn: Option<String>,
    /// Whether the player response scheduled an ad (`adSlots`): the
    /// server's first answer is then a wait for about the ad's length.
    /// Kept only to say why a start is slow.
    pub ad_break_scheduled: bool,
}

impl std::fmt::Debug for SabrStartInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The URL, the config and the token are credentials: lengths only.
        f.debug_struct("SabrStartInput")
            .field("url", &format_args!("<redacted len={}>", self.url.len()))
            .field(
                "ustreamer_config",
                &format_args!("<redacted len={}>", self.ustreamer_config.len()),
            )
            .field(
                "video_itags",
                &self
                    .video_formats
                    .iter()
                    .map(|s| s.itag)
                    .collect::<Vec<_>>(),
            )
            .field(
                "audio_itags",
                &self
                    .audio_formats
                    .iter()
                    .map(|s| s.itag)
                    .collect::<Vec<_>>(),
            )
            .field(
                "player_response_context",
                &format_args!(
                    "<redacted len={}>",
                    self.player_response_context
                        .as_deref()
                        .map_or(0, <[u8]>::len)
                ),
            )
            .field("po_token", &self.po_token.is_some())
            .field("po_token_source", &self.po_token_source.is_some())
            .field("identity", &self.identity)
            .finish()
    }
}

impl SabrStartInput {
    /// Reject obviously-bad input before spawning anything. Error messages
    /// are safe to log: they name fields, never values.
    fn validate(&self) -> Result<(), SabrError> {
        if !self.url.starts_with("https://") || self.url.len() <= "https://".len() {
            return Err(SabrError::InvalidInput(
                "the SABR url must be an https URL".to_string(),
            ));
        }
        if decode_ustreamer_config(&self.ustreamer_config).is_err() {
            return Err(SabrError::InvalidInput(
                "the ustreamer config is not valid base64url".to_string(),
            ));
        }
        if self.video_formats.is_empty() && self.audio_formats.is_empty() {
            return Err(SabrError::InvalidInput(
                "at least one format must be selected".to_string(),
            ));
        }
        Ok(())
    }
}

/// Decode the base64url config. Padding is optional (YouTube sends it,
/// other sources may not).
fn decode_ustreamer_config(encoded: &str) -> Result<Vec<u8>, SabrError> {
    let engine = base64::engine::general_purpose::URL_SAFE_NO_PAD;
    engine
        .decode(encoded.trim_end_matches('='))
        .map_err(|e| SabrError::InvalidInput(format!("ustreamer config did not decode: {e}")))
}

/// The bytes of a PO token for `streamerContext.poToken`. Minters hand
/// out the token as websafe base64 text; the protobuf field carries the
/// DECODED bytes (googlevideo and YouTube.js decode it; the text's own
/// UTF-8 bytes make YouTube answer "attestation pending"). Text that is
/// not base64 is passed through unchanged.
#[must_use]
pub fn po_token_bytes(token: &str) -> Vec<u8> {
    let trimmed = token.trim().trim_end_matches('=');
    base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(trimmed)
        .or_else(|_| base64::engine::general_purpose::STANDARD_NO_PAD.decode(trimmed))
        .unwrap_or_else(|_| token.as_bytes().to_vec())
}

// ── Public output types ──────────────────────────────────────────────

/// One fully-assembled media segment, init segment or not.
#[derive(Debug, Clone)]
pub struct SabrSegment {
    /// Which format this segment belongs to.
    pub format: FormatId,
    /// True for the format's initialization segment.
    pub is_initialization: bool,
    /// The server's sequence number for this segment, if it sent one.
    pub sequence_number: Option<i32>,
    /// Start time of the segment on the media timeline, milliseconds.
    pub start_ms: i64,
    /// Duration of the segment, milliseconds (0 when the server omitted it).
    pub duration_ms: i64,
    /// Byte offset of this segment in the format's byte stream, from the
    /// media header (`0` when the server omitted the field).
    pub start_byte_range: i64,
    /// Nominal bitrate of the segment's format in bits/s, from the media
    /// header, when the server sent one (`Some` only for a positive value).
    pub bitrate_bps: Option<i64>,
    /// The segment bytes.
    pub data: bytes::Bytes,
}

/// What the session emits to its consumer.
#[derive(Debug)]
pub enum SabrItem {
    /// A complete media segment.
    Segment(SabrSegment),
    /// Format initialization metadata (mime type, end of stream info).
    FormatInitialization(FormatInitializationMetadata),
    /// The session ended. After this, `next_item` returns `None`, and
    /// [`SabrSession::terminal_error`] says why.
    EndOfStream,
}

/// Why a SABR session ended. Messages never contain the URL, the config,
/// cookies, tokens or segment bytes.
#[derive(Debug, Clone)]
pub enum SabrError {
    /// The caller passed bad input, or a response broke the protocol in a
    /// way we cannot recover from. Field names only, never values.
    InvalidInput(String),
    /// The endpoint answered with something that is not a UMP stream. The
    /// payload is the received content type (not a secret).
    WrongContentType(String),
    /// The request or the body stream failed. Kind tag plus message text.
    Transport(String),
    /// A UMP frame or protobuf message could not be parsed.
    Parse(String),
    /// The server says this stream needs attestation (protection status
    /// 2 or 3): we cannot play it anonymously with this identity.
    Protection {
        /// The status code from the wire.
        status: i32,
        /// The server's retry advice, for the caller's re-extract logic.
        max_retries: i32,
    },
    /// The server sent an explicit SABR error part.
    Server {
        /// The server's error type tag.
        error_type: String,
        /// The server's error code.
        code: i32,
    },
    /// Too many redirect responses in a row without any media.
    RedirectLoop,
    /// The server kept sending empty media parts.
    Stalled,
    /// A single segment exceeded [`MAX_SEGMENT_DATA_BYTES`], or all
    /// half-received segments together exceeded the session's assembly
    /// cap ([`SabrSession::start_with_assembly_cap`]).
    SegmentTooLarge,
    /// The server asked us to reload the player response before
    /// continuing: the caller must re-extract and start a new session.
    ReloadRequired,
}

impl std::fmt::Display for SabrError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidInput(what) => write!(f, "invalid SABR input: {what}"),
            Self::WrongContentType(got) => {
                write!(
                    f,
                    "SABR endpoint returned content type {got:?}, not a UMP stream"
                )
            }
            Self::Transport(why) => write!(f, "SABR transport failure: {why}"),
            Self::Parse(why) => write!(f, "SABR protocol parse failure: {why}"),
            Self::Protection {
                status,
                max_retries,
            } => write!(
                f,
                "SABR stream is protected (status {status}, server suggests {max_retries} retries)"
            ),
            Self::Server { error_type, code } => {
                write!(f, "SABR server error {code} ({error_type})")
            }
            Self::RedirectLoop => write!(f, "SABR redirected repeatedly without media"),
            Self::Stalled => write!(f, "SABR server stopped sending media bytes"),
            Self::SegmentTooLarge => write!(f, "SABR segment exceeded the size limit"),
            Self::ReloadRequired => {
                write!(f, "SABR server requires a fresh player response")
            }
        }
    }
}

impl std::error::Error for SabrError {}

/// Whether a driver error is a network failure worth a re-post.
fn is_retryable(error: &SabrError) -> bool {
    let SabrError::Transport(message) = error else {
        return false;
    };
    RETRYABLE_TRANSPORT_KINDS
        .iter()
        .any(|kind| message.starts_with(&format!("{kind}: ")))
}

fn transport_error(error: &TransportError) -> SabrError {
    // `kind` is a fixed tag and `message` is reqwest-style text; neither
    // carries the URL.
    SabrError::Transport(format!("{}: {}", error.kind(), error.message()))
}

fn parse_error(error: &UmpError) -> SabrError {
    SabrError::Parse(error.to_string())
}

fn proto_error(error: &ProtoError) -> SabrError {
    SabrError::Parse(error.to_string())
}

// ── Driver state ─────────────────────────────────────────────────────

/// Consumer steering, delivered over one watch channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Control {
    Idle,
    Seek(i64),
    /// Re-issue the next request, as a playing client re-requests: the
    /// response is abandoned but buffer bookkeeping is KEPT (unlike
    /// `Seek`, which restarts delivery and clears it). With a time, the
    /// reported position moves there first (applied once); without one
    /// the request goes out from the current serving frontier.
    Drive(Option<i64>),
    Close,
}

/// What the playback ABR state reports for one format.
struct FormatSpec {
    width: i32,
    height: i32,
    bitrate_bits_per_sec: i64,
}

/// How one response went (reset before each request).
#[derive(Default)]
struct ResponseOutcome {
    /// It delivered media.
    delivered_media: bool,
    /// It ended on a SABR redirect.
    redirected: bool,
    /// The consumer abandoned it (a seek, or a drive once it went quiet).
    steered: bool,
}

/// One server-issued SABR context.
struct StoredContext {
    /// Opaque value, echoed unchanged (never logged).
    value: Vec<u8>,
    /// Sent with requests (else reported as an unsent type).
    active: bool,
}

/// A media part opened by a header and still receiving bytes.
struct Assembling {
    format: FormatId,
    is_initialization: bool,
    sequence_number: Option<i32>,
    start_ms: i64,
    duration_ms: i64,
    bitrate_bps: i64,
    start_byte_range: i64,
    data: Vec<u8>,
}

/// Everything the driver owns between requests. The driver task is the
/// only holder, so nothing here needs locking.
struct DriverVars {
    /// The current endpoint URL (rotates).
    url: String,
    /// The session's content playback nonce.
    cpn: String,
    /// The per-session request counter.
    rn: u64,
    /// The playback cookie echoed from the last policy part.
    playback_cookie: Vec<u8>,
    /// The PO token from the input, echoed on every request.
    po_token: Vec<u8>,
    /// The client identity.
    client_info: ClientInfo,
    /// The browser layout's clock and capabilities (WEB identity only).
    browser: Option<BrowserClock>,
    /// The opaque player response context to echo, if any.
    player_response_context: Vec<u8>,
    /// Selected formats as wire ids.
    video_formats: Vec<FormatId>,
    audio_formats: Vec<FormatId>,
    /// The decoded ustreamer config bytes.
    ustreamer_config: Vec<u8>,
    /// A seek target for the next request, if one is pending.
    requested_start_ms: Option<i64>,
    /// A drive's reported position for the next request, if one is
    /// pending: applied when that request is built, so media still
    /// arriving on the abandoned response cannot raise it again.
    drive_target_ms: Option<i64>,
    /// Set when a wait (parking, a backoff) woke on a control and so
    /// already marked it seen: the loop top must still apply it.
    control_woke: bool,
    /// Transport failures in a row without media (see
    /// [`MAX_TRANSPORT_RETRIES`]).
    transport_retries: u32,
    /// furthest known media end time (our view of player time).
    player_time_ms: i64,
    /// Buffered segments per format (the ranges we advertise), keyed by
    /// (itag, lastModified): delivered segment index -> (start, end).
    buffered: BTreeMap<(i32, u64), BufferedTrack>,
    /// The active video track: reported in top-level field 2 (and the
    /// ABR state viewport) on playback requests.
    active_video: Option<FormatId>,
    /// The active audio track for field 2 (never the same itag as the
    /// active video: a request cannot carry one itag as both).
    active_audio: Option<FormatId>,
    /// Viewport size from the active video format (ABR state f18/f19);
    /// the height also sets the reported resolution class (f21).
    viewport_width: i32,
    viewport_height: i32,
    /// Sum of the active formats' bitrates in bytes/s: the fallback
    /// bandwidth estimate (f23) until measured throughput takes over.
    estimated_bandwidth_bytes_per_sec: i64,
    /// The consumer's pinned formats (yt-sabr-4d) and every input format's
    /// (width, height, bits/s) by itag, to report a pinned track's state.
    pins: SabrPinHandle,
    format_specs: HashMap<i32, FormatSpec>,
    /// A video / audio pin is in effect: playback requests narrow the
    /// preferred formats (16/17) to the pinned track, and report the
    /// pinned bitrates as the bandwidth estimate instead of the measured
    /// (bursty, local) throughput.
    pinned_video: bool,
    pinned_audio: bool,
    /// Non-init media bytes delivered this session, and when the first
    /// arrived: the measured throughput reported as f23 on playback.
    media_bytes: i64,
    first_media_at: Option<std::time::Instant>,
    /// Every STREAM_PROTECTION_STATUS (58) status value seen, in order:
    /// diagnostics only (the crate has no logger), shared with the
    /// session handle so tests and callers can record the evidence.
    protection_statuses: Arc<std::sync::Mutex<Vec<i32>>>,
    /// The end of the last announced server wait (see [`ServerWait`]).
    server_wait: ServerWait,
    /// Re-mints the PO token on protection status 2/3, when the caller
    /// gave a source (web-1).
    token_refresh: Option<crate::po_token_refresh::TokenRefresh>,
    /// The audio track id every request's player state names.
    audio_track_id: String,
    /// Open media parts keyed by header id.
    assembling: HashMap<u64, Assembling>,
    /// Cap on the bytes held in `assembling`, all entries together.
    max_assembling_bytes: usize,
    /// Header id of the most recent non-init media part (MediaEnd has no
    /// id of its own, so this disambiguates).
    last_media_id: Option<u64>,
    /// Consecutive empty media parts.
    consecutive_empty_media: u32,
    /// Consecutive responses that ended on a redirect without delivering
    /// media.
    redirects_without_media: u32,
    /// How the current response went.
    response: ResponseOutcome,
    /// Consecutive answers that ended on their own with no media and no
    /// redirect.
    empty_answers: u32,

    /// Count of each part type observed, for diagnostics.
    observed: BTreeMap<u32, u64>,
    /// Server-issued SABR contexts (part 57) by type: echoed in every
    /// request's streamer context while active, else listed as unsent
    /// (reference-client behaviour; parts 57 and 59).
    sabr_contexts: BTreeMap<i32, StoredContext>,
    /// Formats whose initialization (FIM part 42 or init push) arrived,
    /// by (itag, lastModified). Field 2 declares only these: listing a
    /// format there tells YouTube we hold its init, so it never sends
    /// one (desktop web, live 2026-12-06).
    initialized: HashSet<(i32, u64)>,
}

impl DriverVars {
    fn new(input: &SabrStartInput, config: Vec<u8>, setup: DriverSetup) -> Self {
        let DriverSetup {
            cells:
                SharedCells {
                    protection_statuses,
                    server_wait,
                },
            pins,
            max_assembling_bytes,
        } = setup;
        let format_specs = input
            .video_formats
            .iter()
            .chain(input.audio_formats.iter())
            .map(|f| {
                let spec = FormatSpec {
                    width: f.width,
                    height: f.height,
                    bitrate_bits_per_sec: f.bitrate_bits_per_sec.max(0),
                };
                (f.itag, spec)
            })
            .collect();
        // The active tracks are the head of each ladder: what we serve
        // first. One video and one audio at most, never one itag as both
        // (reference-client request rule).
        let active_video = input.video_formats.first().map(SabrFormat::to_format_id);
        let active_audio = input
            .audio_formats
            .first()
            .map(SabrFormat::to_format_id)
            .filter(|audio| {
                active_video
                    .as_ref()
                    .is_none_or(|video| video.itag != audio.itag)
            });
        let viewport = active_video
            .as_ref()
            .and_then(|_| input.video_formats.first())
            .map(|format| (format.width, format.height))
            .unwrap_or((0, 0));
        let estimated_bandwidth_bytes_per_sec = input
            .video_formats
            .first()
            .into_iter()
            .chain(input.audio_formats.first())
            .map(|format| format.bitrate_bits_per_sec.max(0))
            .sum::<i64>()
            / 8;
        Self {
            url: input.url.clone(),
            cpn: input.cpn.clone().unwrap_or_else(new_content_playback_nonce),
            rn: 0,
            playback_cookie: Vec::new(),
            po_token: input.po_token.clone().unwrap_or_default(),
            client_info: input.identity.to_client_info(),
            browser: input.identity.browser.clone().map(BrowserClock::new),
            player_response_context: input.player_response_context.clone().unwrap_or_default(),
            video_formats: input
                .video_formats
                .iter()
                .map(SabrFormat::to_format_id)
                .collect(),
            audio_formats: input
                .audio_formats
                .iter()
                .map(SabrFormat::to_format_id)
                .collect(),
            active_video,
            active_audio,
            viewport_width: viewport.0,
            viewport_height: viewport.1,
            estimated_bandwidth_bytes_per_sec,
            pins,
            format_specs,
            pinned_video: false,
            pinned_audio: false,
            media_bytes: 0,
            first_media_at: None,
            protection_statuses,
            server_wait,
            token_refresh: input
                .po_token_source
                .clone()
                .map(crate::po_token_refresh::TokenRefresh::new),
            audio_track_id: input.audio_track_id.clone(),
            ustreamer_config: config,
            requested_start_ms: None,
            drive_target_ms: None,
            control_woke: false,
            transport_retries: 0,
            player_time_ms: 0,
            buffered: BTreeMap::new(),
            assembling: HashMap::new(),
            max_assembling_bytes,
            last_media_id: None,
            consecutive_empty_media: 0,
            redirects_without_media: 0,
            response: ResponseOutcome::default(),
            empty_answers: 0,

            observed: BTreeMap::new(),
            sabr_contexts: BTreeMap::new(),
            initialized: HashSet::new(),
        }
    }

    /// Reset everything a seek invalidates. Init segments stay valid: the
    /// player keeps them across a seek.
    fn apply_seek(&mut self, milliseconds: i64) {
        if let Some(clock) = self.browser.as_mut() {
            clock.last_seek = std::time::Instant::now();
        }
        self.requested_start_ms = Some(milliseconds.max(0));
        self.drive_target_ms = None;
        self.player_time_ms = milliseconds.max(0);
        self.buffered.clear();
        self.assembling.clear();
        self.last_media_id = None;
        self.consecutive_empty_media = 0;
    }

    fn next_rn(&mut self) -> u64 {
        let current = self.rn;
        self.rn += 1;
        current
    }

    /// Adopt the consumer's pinned formats as the active tracks (yt-sabr-4d).
    fn apply_pins(&mut self) {
        let pins = self.pins.snapshot();
        let find = |formats: &[FormatId], pin: &FormatId| {
            formats
                .iter()
                .find(|f| f.itag == pin.itag && f.last_modified == pin.last_modified)
                .cloned()
        };
        if let Some(video) = pins
            .video
            .as_ref()
            .and_then(|p| find(&self.video_formats, p))
        {
            if let Some(spec) = self.format_specs.get(&video.itag) {
                self.viewport_width = spec.width;
                self.viewport_height = spec.height;
                let resolution = spec.width.min(spec.height);
                if let Some(clock) = self.browser.as_mut()
                    && clock.manual.is_none_or(|(_, picked)| picked != resolution)
                {
                    clock.manual = Some((std::time::Instant::now(), resolution));
                }
            }
            self.active_video = Some(video);
            self.pinned_video = true;
        }
        if let Some(audio) = pins
            .audio
            .as_ref()
            .and_then(|p| find(&self.audio_formats, p))
            && self
                .active_video
                .as_ref()
                .is_none_or(|v| v.itag != audio.itag)
        {
            self.active_audio = Some(audio);
            self.pinned_audio = true;
        }
        if self.pinned_video || self.pinned_audio {
            self.estimated_bandwidth_bytes_per_sec = self
                .active_video
                .iter()
                .chain(self.active_audio.iter())
                .filter_map(|f| self.format_specs.get(&f.itag))
                .map(|spec| spec.bitrate_bits_per_sec)
                .sum::<i64>()
                / 8;
        }
    }

    /// Bandwidth estimate for the playback ABR state (f23): the pinned
    /// bitrates while a pin is in effect, else measured throughput once a
    /// meaningful window of media has arrived, else the estimate from the
    /// active bitrates.
    fn bandwidth_estimate(&self) -> i64 {
        if self.pinned_video || self.pinned_audio {
            return self.estimated_bandwidth_bytes_per_sec;
        }
        if let Some(since) = self.first_media_at {
            let micros = since.elapsed().as_micros().max(1) as i64;
            // Only trust the measurement once at least a quarter second
            // of streaming has been observed.
            if self.media_bytes > 0 && micros >= 250_000 {
                return self.media_bytes.saturating_mul(1_000_000) / micros;
            }
        }
        self.estimated_bandwidth_bytes_per_sec
    }
}

/// Delivered (received) media segments of one format, keyed by wire
/// segment index. The request layer advertises only up to the last
/// contiguous run — never past a hole.
struct BufferedTrack {
    format: FormatId,
    /// Segment index -> (start ms, end ms), received segments only.
    ranges: BTreeMap<i64, (i64, i64)>,
}

/// The result of handling one decoded part.
enum PartAction {
    /// Keep reading this response.
    Continue,
    /// This response is over (the session URL rotated); issue a new request.
    Rotate,
    /// The session must end with this error.
    End(SabrError),
}

/// Preferred format ids (fields 16/17): the pinned track alone once the
/// consumer pinned one (reference clients send only their chosen format;
/// the full ladder lets YouTube's ABR push any rung), else every format.
fn preferred(pinned: bool, active: &Option<FormatId>, all: &[FormatId]) -> Vec<FormatId> {
    match active {
        Some(format) if pinned => vec![format.clone()],
        _ => all.to_vec(),
    }
}

/// Build the next request body: our ABR state plus the selected formats,
/// the config, and the streamer context with identity, cookie and token.
fn build_request(vars: &mut DriverVars) -> Vec<u8> {
    vars.apply_pins();
    if let Some(target_ms) = vars.drive_target_ms.take() {
        vars.player_time_ms = target_ms;
    }
    // A request without `media_start_time_ms` is a PREPARATION: it is the
    // only shape measured to make YouTube push FORMAT_INITIALIZATION_
    // METADATA + the init segment (live captures 2026-12-02; sending the
    // field on the first request turned those pushes off entirely).
    // Only the FIRST request (rn 0) is a PREPARATION: the reference
    // client includes playback state (active tracks, media start, full
    // ABR state) in EVERY follow-up request, whether or not the inits
    // have arrived yet (PipePipe request docs: "playback state is
    // included for a follow-up request"). Repeated preparations are the
    // one shape measured to keep YouTube in the preparation push.
    let first_request = vars.rn == 0;
    let media_start_time_ms = vars
        .requested_start_ms
        .take()
        .or_else(|| (!first_request).then_some(vars.player_time_ms.max(0)));
    // A request that carries a media start time is a PLAYBACK request:
    // it declares the active tracks (top-level field 2) and reports the
    // full player state. A PREPARATION request has no active tracks.
    let playback = media_start_time_ms.is_some();
    let buffered_ranges = vars.buffered.values().filter_map(buffered_range).collect();
    let mut state = ClientAbrState {
        player_time_ms: vars.player_time_ms,
        visibility: VISIBILITY_VISIBLE,
        audio_track_id: vars.audio_track_id.clone(),
        ..Default::default()
    };
    if playback {
        state.viewport_width = vars.viewport_width;
        state.viewport_height = vars.viewport_height;
        if vars.viewport_height > 0 {
            state.sticky_resolution = vars.viewport_height.max(MIN_REPORTED_RESOLUTION_HEIGHT);
        }
        state.bandwidth_estimate = vars.bandwidth_estimate();
        // Track modes are only reported when one track type is missing.
        state.enabled_track_types =
            match (vars.video_formats.is_empty(), vars.audio_formats.is_empty()) {
                (false, true) => TRACK_MODE_VIDEO_ONLY,
                (true, false) => TRACK_MODE_AUDIO_ONLY,
                _ => 0,
            };
    }
    let active_format_ids = if playback {
        vars.active_audio
            .iter()
            .chain(vars.active_video.iter())
            .filter(|f| vars.initialized.contains(&(f.itag, f.last_modified)))
            .cloned()
            .collect()
    } else {
        Vec::new()
    };
    let mut sabr_contexts = Vec::new();
    let mut unsent_sabr_context_types = Vec::new();
    for (&context_type, stored) in &vars.sabr_contexts {
        if stored.active {
            sabr_contexts.push(messages::SabrContext {
                context_type,
                value: stored.value.clone(),
            });
        } else {
            unsent_sabr_context_types.push(context_type);
        }
    }
    if !vars.player_response_context.is_empty()
        && !vars
            .sabr_contexts
            .contains_key(&PLAYER_RESPONSE_CONTEXT_TYPE)
    {
        sabr_contexts.push(messages::SabrContext {
            context_type: PLAYER_RESPONSE_CONTEXT_TYPE,
            value: vars.player_response_context.clone(),
        });
    }
    if let Some(clock) = &vars.browser {
        let stage = if first_request {
            RequestStage::First
        } else if active_format_ids.is_empty() {
            RequestStage::AwaitingInits
        } else {
            RequestStage::Streaming
        };
        browser_state(&mut state, clock, vars, stage);
    }
    let request = VideoPlaybackAbrRequest {
        client_abr_state: Some(state),
        initialization_format_ids: active_format_ids,
        buffered_ranges,
        // sabr-web-5: the browser never sends the media start time; it
        // seeks by its player time (28) alone, which YouTube streams from
        // (live 12-24: playback and seeks without it). Internally the
        // field still marks a playback request.
        media_start_time_ms: if vars.browser.is_some() {
            None
        } else {
            media_start_time_ms
        },
        video_playback_ustreamer_config: vars.ustreamer_config.clone(),
        selected_video_format_ids: preferred(
            playback && vars.pinned_video,
            &vars.active_video,
            &vars.video_formats,
        ),
        selected_audio_format_ids: preferred(
            playback && vars.pinned_audio,
            &vars.active_audio,
            &vars.audio_formats,
        ),
        streamer_context: Some(StreamerContext {
            client_info: Some(vars.client_info.clone()),
            po_token: vars.po_token.clone(),
            playback_cookie: vars.playback_cookie.clone(),
            sabr_contexts,
            unsent_sabr_context_types,
        }),
        browser_encoding: vars.browser.is_some(),
        ..Default::default()
    };
    request.to_bytes()
}

/// The sabrContexts type number for the opaque player response echo.
/// UNVERIFIED: observed in reference implementations, not captured.
const PLAYER_RESPONSE_CONTEXT_TYPE: i32 = 0;

/// Does this content type describe a UMP stream? Parameters (`;`) and case
/// are tolerated. YouTube answers with `application/vnd.yt-ump` (verified
/// live 2026-12-01); upstream implementations also document the
/// `...yt-ustreamer` spelling for the media payload.
fn is_ump_content_type(content_type: Option<&str>) -> bool {
    let Some(raw) = content_type else {
        return false;
    };
    let base = raw.split(';').next().unwrap_or("").trim();
    base.eq_ignore_ascii_case(ACCEPT_CONTENT_TYPE)
        || base.eq_ignore_ascii_case(USTREAMER_CONTENT_TYPE)
}

// ── The driver task ──────────────────────────────────────────────────

async fn run_driver<T: SabrTransport + Send + Sync + 'static>(
    input: SabrStartInput,
    transport: T,
    tx: mpsc::Sender<SabrItem>,
    mut control_rx: watch::Receiver<Control>,
    terminal: Arc<std::sync::Mutex<Option<SabrError>>>,
    setup: DriverSetup,
) {
    let config = match decode_ustreamer_config(&input.ustreamer_config) {
        Ok(config) => config,
        Err(error) => {
            finish(&tx, &terminal, Some(error));
            return;
        }
    };
    let mut vars = DriverVars::new(&input, config, setup);
    loop {
        // Consumer steering takes priority over everything else. A seek or
        // a drive applies once, when it is new: the watch keeps the last
        // value, and re-applying a seek on every request restarted
        // delivery at the old target and dropped the buffer report each
        // time (seek ping-pong, measured 2026-12-19).
        let fresh_control =
            std::mem::take(&mut vars.control_woke) || control_rx.has_changed().unwrap_or(false);
        match *control_rx.borrow_and_update() {
            Control::Close => break,
            Control::Seek(ms) if fresh_control => vars.apply_seek(ms),
            Control::Drive(Some(ms)) if fresh_control => vars.drive_target_ms = Some(ms.max(0)),
            // A pending drive needs no other bookkeeping: this very
            // iteration of the loop re-posts the request.
            Control::Idle | Control::Seek(_) | Control::Drive(_) => {}
        }
        vars.response = ResponseOutcome::default();
        let outcome = stream_one_response(&transport, &mut vars, &mut control_rx, &tx).await;
        if let Err(error) = outcome {
            if !is_retryable(&error) || vars.transport_retries >= MAX_TRANSPORT_RETRIES {
                finish(&tx, &terminal, Some(error));
                return;
            }
            vars.transport_retries += 1;
            // Wait a little (longer each time) before re-posting; a steer
            // ends the wait and the loop top applies it.
            tokio::select! {
                () = tokio::time::sleep(TRANSPORT_RETRY_STEP * vars.transport_retries) => {}
                changed = control_rx.changed() => vars.control_woke = changed.is_ok(),
            }
            if tx.is_closed() {
                break;
            }
            continue;
        }
        if vars.response.delivered_media {
            vars.transport_retries = 0;
            vars.redirects_without_media = 0;
            vars.empty_answers = 0;
        } else if vars.response.steered {
            // A response the consumer abandoned for a seek or a drive says
            // nothing about the server (a browser seek ended sessions as
            // "redirect loop" before, live 2026-12-06).
        } else if vars.response.redirected {
            if vars.redirects_without_media >= MAX_CONSECUTIVE_REDIRECTS_WITHOUT_MEDIA {
                finish(&tx, &terminal, Some(SabrError::RedirectLoop));
                return;
            }
            vars.redirects_without_media += 1;
        } else {
            // An empty answer on its own: YouTube has nothing more to push
            // from here (typically the end of the video — the driver keeps
            // asking for the next window, so it reaches the end early).
            // After a few in a row, park until the consumer steers (a seek
            // back to an evicted segment, or a drive) instead of polling
            // or failing; a failed session answered 502 for every later
            // segment (live 2026-12-06).
            vars.empty_answers += 1;
            if vars.empty_answers >= MAX_EMPTY_ANSWERS_BEFORE_PARKING {
                vars.empty_answers = 0;
                if control_rx.changed().await.is_err() {
                    break; // the session handle is gone
                }
                vars.control_woke = true;
            }
        }
        if tx.is_closed() {
            break;
        }
    }
    finish(&tx, &terminal, None);
}

/// Deliver the end-of-stream item, then record the terminal cause. The
/// consumer still drains everything already queued before `next_item`
/// returns `None`.
fn finish(
    tx: &mpsc::Sender<SabrItem>,
    terminal: &Arc<std::sync::Mutex<Option<SabrError>>>,
    error: Option<SabrError>,
) {
    let locked = terminal.lock();
    match locked {
        Ok(mut slot) => {
            if slot.is_none() {
                *slot = error;
            }
        }
        Err(poisoned) => {
            let mut slot = poisoned.into_inner();
            if slot.is_none() {
                *slot = error;
            }
        }
    }
    // The consumer may already be gone, or its queue full: then the item
    // is lost, and the consumer sees `None` once the queue drains, with
    // the cause still in `terminal_error`.
    let _ = tx.try_send(SabrItem::EndOfStream);
}

/// Issue one request and stream its response until the response body
/// ends, a terminal error appears, or the consumer steers us away.
async fn stream_one_response<T: SabrTransport + ?Sized>(
    transport: &T,
    vars: &mut DriverVars,
    control_rx: &mut watch::Receiver<Control>,
    tx: &mpsc::Sender<SabrItem>,
) -> Result<(), SabrError> {
    // web-1: a refusal in the last answer asked for a new PO token.
    if let Some(refresh) = vars.token_refresh.as_mut()
        && let Some(token) = refresh.mint_if_needed().await
    {
        vars.po_token = token;
    }
    let body = build_request(vars);
    let rn = vars.next_rn();
    let query = match vars.browser {
        // The browser counts requests from 1 and names its version.
        Some(_) => SabrQuery::new(vars.cpn.clone(), rn + 1)
            .with_client_version(vars.client_info.client_version.clone()),
        None => SabrQuery::new(vars.cpn.clone(), rn),
    };
    let post = transport.post(vars.url.clone(), &query, body);
    tokio::pin!(post);
    // The wait for the response headers is steerable too: at the end of a
    // video YouTube may hold a request without answering, and a seek back
    // (a quality switch) then never got through (measured 2026-12-19,
    // IOS client: Shaka timed out after 30 s).
    let posted_at = tokio::time::Instant::now();
    let mut drive_waiting = false;
    let response = loop {
        tokio::select! {
            response = &mut post => break response.map_err(|e| transport_error(&e))?,
            () = tokio::time::sleep_until(posted_at + DRIVE_QUIET), if drive_waiting => {
                vars.response.steered = true;
                return Ok(());
            }
            changed = control_rx.changed() => {
                if changed.is_err() {
                    // The session handle is gone; nobody to steer.
                    return Ok(());
                }
                match *control_rx.borrow_and_update() {
                    Control::Seek(ms) => {
                        vars.apply_seek(ms);
                        vars.response.steered = true;
                        return Ok(());
                    }
                    Control::Drive(target_ms) => {
                        if let Some(milliseconds) = target_ms {
                            vars.drive_target_ms = Some(milliseconds.max(0));
                        }
                        drive_waiting = true;
                    }
                    Control::Close => return Ok(()),
                    Control::Idle => {}
                }
            }
        }
    };
    if let Some(clock) = vars.browser.as_mut() {
        clock.latency_ms = Some(posted_at.elapsed().as_millis() as i64);
    }
    if !is_ump_content_type(response.content_type.as_deref()) {
        return Err(SabrError::WrongContentType(
            response.content_type.unwrap_or_default(),
        ));
    }

    let mut reader = UmpReader::new();
    let mut body = response.body;
    let mut backoff_ms: Option<i64> = None;
    let mut redirect_seen = false;
    let mut last_chunk_at = tokio::time::Instant::now();
    let mut drive_pending = false;
    'response: loop {
        let chunk = tokio::select! {
            () = tokio::time::sleep_until(last_chunk_at + DRIVE_QUIET), if drive_pending => {
                // The response went quiet with a drive waiting: re-post.
                vars.response.steered = true;
                return Ok(());
            }
            changed = control_rx.changed() => {
                if changed.is_err() {
                    // The session handle is gone; nobody to steer.
                    break 'response;
                }
                match *control_rx.borrow_and_update() {
                    Control::Seek(ms) => {
                        vars.apply_seek(ms);
                        vars.response.steered = true;
                        return Ok(());
                    }
                    Control::Drive(target_ms) => {
                        if let Some(milliseconds) = target_ms {
                            vars.drive_target_ms = Some(milliseconds.max(0));
                        }
                        // Abandon this response once it is silent and
                        // re-post from the frontier: buffer report and
                        // position stay, so the next request looks like
                        // a playing client asking for more ahead of its
                        // position. While bytes still flow, wait.
                        if last_chunk_at.elapsed() >= DRIVE_QUIET {
                            vars.response.steered = true;
                            return Ok(());
                        }
                        drive_pending = true;
                        continue 'response;
                    }
                    Control::Close => return Ok(()),
                    Control::Idle => continue 'response,
                }
            }
            next = body.next() => next,
        };
        let Some(chunk) = chunk else { break 'response };
        last_chunk_at = tokio::time::Instant::now();
        let bytes = chunk.map_err(|e| transport_error(&e))?;
        reader.feed(&bytes).map_err(|e| parse_error(&e))?;
        while let Some(part) = reader.next_part().map_err(|e| parse_error(&e))? {
            count_part_type(&mut vars.observed, part.part_type);
            let decoded = classify(part.part_type, &part.payload).map_err(|e| proto_error(&e))?;
            let action = match decoded {
                DecodedPart::NextRequestPolicy(policy) => {
                    if !policy.playback_cookie.is_empty() {
                        vars.playback_cookie = policy.playback_cookie;
                    }
                    if policy.backoff_ms > 0 {
                        backoff_ms = Some(policy.backoff_ms);
                    }
                    PartAction::Continue
                }
                DecodedPart::SabrRedirect(redirect) => {
                    let rotated = if vars.browser.is_some() {
                        redirect_target(&redirect.url)
                    } else {
                        rotate_url(&vars.url, &redirect.url)
                    };
                    match rotated {
                        Some(next) => {
                            vars.url = next;
                            redirect_seen = true;
                            PartAction::Rotate
                        }
                        None => PartAction::End(SabrError::Parse(
                            "the redirect target is not an https URL".to_string(),
                        )),
                    }
                }
                other => handle_part(other, vars, tx).await?,
            };
            match action {
                PartAction::Continue => {}
                PartAction::Rotate => {
                    // A redirect ends this response: the new URL takes over
                    // for the next request.
                    vars.response.redirected = true;
                    break 'response;
                }
                PartAction::End(error) => return Err(error),
            }
        }
    }
    // A response we left because of a redirect may well end mid-frame:
    // only a naturally-terminated body must parse cleanly end to end.
    if !redirect_seen {
        reader.finish().map_err(|e| parse_error(&e))?;
    }

    if let Some(ms) = backoff_ms {
        if ms > MAX_BACKOFF_MS {
            return Err(SabrError::InvalidInput(format!(
                "server requested a {ms} ms backoff, longer than the {MAX_BACKOFF_MS} ms limit"
            )));
        }
        let until = tokio::time::Instant::now() + std::time::Duration::from_millis(ms as u64);
        *crate::lock_or_recover(&vars.server_wait) = Some(until);
        // Sleep the backoff, but wake early if the consumer steers.
        tokio::select! {
            _ = tokio::time::sleep(std::time::Duration::from_millis(ms as u64)) => {}
            changed = control_rx.changed() => {
                // The loop top applies it: a seek dropped here was lost
                // (IOS answers carry a backoff near the end, 2026-12-19).
                vars.control_woke = changed.is_ok();
            }
        }
    }
    Ok(())
}

/// The query parameters every request appends ([`SabrQuery`]).
const OWN_QUERY_PARAMETERS: [&str; 4] = ["cpn", "cver", "rn", "alr"];

/// The session URL after a redirect, for a browser-layout session: the
/// target as given (its query carries its own signature and routing,
/// `redirect_counter`, `cms_redirect`, ...: live 12-24), minus the
/// parameters every request appends, which it echoes from our last
/// request. `None` when the target is not an https URL.
pub(crate) fn redirect_target(target: &str) -> Option<String> {
    if !target.starts_with("https://") || target.len() <= "https://".len() {
        return None;
    }
    let Some((base, query)) = target.split_once('?') else {
        return Some(target.to_string());
    };
    let kept: Vec<&str> = query
        .split('&')
        .filter(|pair| {
            let key = pair.split_once('=').map_or(*pair, |(key, _)| key);
            !pair.is_empty() && !OWN_QUERY_PARAMETERS.contains(&key)
        })
        .collect();
    Some(format!("{base}?{}", kept.join("&")))
}

/// Rotate the session URL on a server redirect: keep our query
/// parameters, take everything else from the redirect target. Returns
/// `None` when the target is not an https URL.
fn rotate_url(current: &str, target: &str) -> Option<String> {
    let query_start = current.find('?')?;
    let query = &current[query_start..];
    if !target.starts_with("https://") || target.len() <= "https://".len() {
        return None;
    }
    let mut rotated = target.to_string();
    if let Some(existing) = rotated.find('?') {
        rotated.truncate(existing);
    }
    rotated.push_str(query);
    Some(rotated)
}

/// Bytes received so far into all half-received segments.
fn assembling_bytes(vars: &DriverVars) -> usize {
    vars.assembling.values().map(|open| open.data.len()).sum()
}

/// Bytes reserved for all half-received segments (at least the bytes
/// received).
fn reserved_bytes(vars: &DriverVars) -> usize {
    vars.assembling
        .values()
        .map(|open| open.data.capacity())
        .sum()
}

/// Count one part of `part_type` in the diagnostics table. A type not yet
/// in a full table is not added: the type number is the server's.
fn count_part_type(observed: &mut BTreeMap<u32, u64>, part_type: u32) {
    if let Some(count) = observed.get_mut(&part_type) {
        *count = count.saturating_add(1);
    } else if observed.len() < MAX_OBSERVED_PART_TYPES {
        observed.insert(part_type, 1);
    }
}

/// Handle one decoded part: assemble media, deliver segments, report the
/// terminal conditions.
async fn handle_part(
    part: DecodedPart,
    vars: &mut DriverVars,
    tx: &mpsc::Sender<SabrItem>,
) -> Result<PartAction, SabrError> {
    match part {
        DecodedPart::MediaHeader(header) => {
            if header.header_id > u64::from(u8::MAX) {
                // Media parts reference headers by a single byte, so a
                // larger id can never be completed: ignore it.
                return Ok(PartAction::Continue);
            }
            let is_init = header.is_initialization_segment;
            let format = FormatId {
                itag: header.itag,
                last_modified: header.last_modified,
                xtags: header.xtags.clone(),
            };
            if is_init {
                vars.initialized.insert((format.itag, format.last_modified));
                // Until a player pins its format, follow the one YouTube
                // chose to start with: reporting the ladder head instead
                // ramps the push away from it (yt-sabr-4d live runs).
                vars.pins.adopt(&format);
            }
            // The header names the segment's exact size: reserve it once,
            // so the bytes are not copied again each time the buffer
            // grows, and the cached segment keeps no spare capacity the
            // stream's byte cap does not count. Only a hint: more bytes
            // still grow the buffer, and the size limit still applies.
            // The reservations of all open segments stay within the
            // assembly cap: a hostile server opening many headers with
            // huge sizes must not reserve memory it never sends.
            let replaced = vars
                .assembling
                .get(&header.header_id)
                .map_or(0, |open| open.data.capacity());
            let budget = vars
                .max_assembling_bytes
                .saturating_sub(reserved_bytes(vars).saturating_sub(replaced));
            let capacity = header
                .segment_length_bytes
                .and_then(|length| usize::try_from(length).ok())
                .map_or(0, |length| length.min(MAX_SEGMENT_DATA_BYTES).min(budget));
            let entry = Assembling {
                format,
                is_initialization: is_init,
                sequence_number: Some(header.sequence_number),
                start_ms: header.resolved_start_ms(),
                duration_ms: header.resolved_duration_ms(),
                bitrate_bps: header.bitrate_bps,
                start_byte_range: header.start_byte_range,
                data: Vec::with_capacity(capacity),
            };
            vars.assembling.insert(header.header_id, entry);
            Ok(PartAction::Continue)
        }
        DecodedPart::Media { header_id, bytes } => {
            let id = u64::from(header_id);
            let open_total = assembling_bytes(vars);
            let Some(entry) = vars.assembling.get_mut(&id) else {
                // A media part with no open header: ignore it (the count
                // of unknown/orphan parts is kept by the caller).
                return Ok(PartAction::Continue);
            };
            if entry.data.len() + bytes.len() > MAX_SEGMENT_DATA_BYTES {
                return Ok(PartAction::End(SabrError::SegmentTooLarge));
            }
            if open_total.saturating_add(bytes.len()) > vars.max_assembling_bytes {
                // Too many half-received segments at once: a hostile or
                // broken server, never real traffic (see the default).
                return Ok(PartAction::End(SabrError::SegmentTooLarge));
            }
            entry.data.extend_from_slice(&bytes);
            // MediaEnd has no id of its own: this records which segment
            // was last receiving data.
            vars.last_media_id = Some(id);
            if bytes.is_empty() {
                vars.consecutive_empty_media += 1;
                if vars.consecutive_empty_media > MAX_CONSECUTIVE_EMPTY_MEDIA {
                    return Ok(PartAction::End(SabrError::Stalled));
                }
            } else {
                vars.consecutive_empty_media = 0;
            }
            Ok(PartAction::Continue)
        }
        DecodedPart::MediaEnd => {
            let Some(id) = pick_completed_segment(vars) else {
                return Ok(PartAction::Continue);
            };
            let Some(entry) = vars.assembling.remove(&id) else {
                return Ok(PartAction::Continue);
            };
            vars.last_media_id = None;
            if entry.data.is_empty() {
                // An empty segment is not worth delivering; the empty-part
                // counter already catches a stalled server.
                return Ok(PartAction::Continue);
            }
            if !entry.is_initialization {
                // Saturating: both times are the server's varints, and an
                // overflow panicked the driver (debug) or wrapped (release).
                vars.player_time_ms = vars
                    .player_time_ms
                    .max(entry.start_ms.saturating_add(entry.duration_ms));
                record_buffered(vars, &entry);
                if vars.first_media_at.is_none() {
                    vars.first_media_at = Some(std::time::Instant::now());
                }
                vars.media_bytes = vars.media_bytes.saturating_add(entry.data.len() as i64);
            }
            vars.response.delivered_media = true;
            let segment = SabrSegment {
                format: entry.format,
                is_initialization: entry.is_initialization,
                sequence_number: entry.sequence_number,
                start_ms: entry.start_ms,
                duration_ms: entry.duration_ms,
                start_byte_range: entry.start_byte_range,
                bitrate_bps: if entry.bitrate_bps > 0 {
                    Some(entry.bitrate_bps)
                } else {
                    None
                },
                data: bytes::Bytes::from(entry.data),
            };
            if tx.send(SabrItem::Segment(segment)).await.is_err() {
                // The consumer is gone: end cleanly.
                return Ok(PartAction::End(SabrError::InvalidInput(
                    "the consumer hung up".to_string(),
                )));
            }
            Ok(PartAction::Continue)
        }
        DecodedPart::FormatInitializationMetadata(fim) => {
            if let Some(format) = fim.format.as_ref() {
                vars.initialized.insert((format.itag, format.last_modified));
            }
            if tx.send(SabrItem::FormatInitialization(fim)).await.is_err() {
                return Ok(PartAction::End(SabrError::InvalidInput(
                    "the consumer hung up".to_string(),
                )));
            }
            Ok(PartAction::Continue)
        }
        DecodedPart::StreamProtectionStatus(status) => {
            // STREAM_PROTECTION_STATUS (58): record the STATUS VALUE in
            // the session diagnostics (this crate has no logger; the
            // values are the evidence the live tests print). A 2 or a 3
            // is the PO-token wall: with a token source the session mints
            // a new token and keeps the media (web-1), otherwise it ends.
            if let Ok(mut seen) = vars.protection_statuses.lock()
                && seen.len() < MAX_RECORDED_PROTECTION_STATUSES
            {
                seen.push(status.status);
            }
            match status.state() {
                ProtectionState::Ok => {
                    if let Some(refresh) = vars.token_refresh.as_mut() {
                        refresh.on_ok();
                    }
                    Ok(PartAction::Continue)
                }
                ProtectionState::AttestationPending | ProtectionState::Protected => {
                    let verdict = vars
                        .token_refresh
                        .as_mut()
                        .map(|refresh| refresh.on_refused(status.status, status.max_retries));
                    if verdict == Some(crate::po_token_refresh::RefreshVerdict::Continue) {
                        return Ok(PartAction::Continue);
                    }
                    Ok(PartAction::End(SabrError::Protection {
                        status: status.status,
                        max_retries: status.max_retries,
                    }))
                }
                // Any status we do not know: pass it through and let the
                // stream prove whether it really works.
                ProtectionState::Unknown(_) => Ok(PartAction::Continue),
            }
        }
        DecodedPart::SabrError(error) => Ok(PartAction::End(SabrError::Server {
            error_type: error.error_type,
            code: error.code,
        })),
        DecodedPart::ReloadPlayerResponse => Ok(PartAction::End(SabrError::ReloadRequired)),
        DecodedPart::SabrContextUpdate(update) => {
            let keep = update.write_policy == CONTEXT_WRITE_POLICY_KEEP_EXISTING
                && vars.sabr_contexts.contains_key(&update.context_type);
            if !keep {
                let active = update.send_by_default
                    || vars
                        .sabr_contexts
                        .get(&update.context_type)
                        .is_some_and(|stored| stored.active);
                vars.sabr_contexts.insert(
                    update.context_type,
                    StoredContext {
                        value: update.value,
                        active,
                    },
                );
            }
            Ok(PartAction::Continue)
        }
        DecodedPart::SabrContextSendingPolicy(policy) => {
            for context_type in policy.start {
                if let Some(stored) = vars.sabr_contexts.get_mut(&context_type) {
                    stored.active = true;
                }
            }
            for context_type in policy.stop {
                if let Some(stored) = vars.sabr_contexts.get_mut(&context_type) {
                    stored.active = false;
                }
            }
            for context_type in policy.discard {
                vars.sabr_contexts.remove(&context_type);
            }
            Ok(PartAction::Continue)
        }
        DecodedPart::NextRequestPolicy(_) | DecodedPart::SabrRedirect(_) => {
            // Handled by the caller before reaching here.
            Ok(PartAction::Continue)
        }
        // Live metadata and anything unknown: observed and ignored; the
        // count already happened in the caller.
        DecodedPart::Unknown { .. } => Ok(PartAction::Continue),
    }
}

/// Which open segment a `MediaEnd` closes: the one most recently received
/// data for, or, if that is gone, the only open one when there is exactly
/// one. Ambiguity (two formats open, no marker) is left open — the next
/// header for that id will replace it.
fn pick_completed_segment(vars: &mut DriverVars) -> Option<u64> {
    if let Some(id) = vars.last_media_id
        && vars.assembling.contains_key(&id)
    {
        return Some(id);
    }
    let mut ids = vars.assembling.keys().copied();
    let only = ids.next()?;
    if ids.next().is_some() {
        None
    } else {
        Some(only)
    }
}

/// Merge a delivered media segment into the per-format buffer we report,
/// keyed by its wire segment index.
fn record_buffered(vars: &mut DriverVars, entry: &Assembling) {
    let Some(sequence) = entry.sequence_number else {
        return;
    };
    let start = entry.start_ms;
    let end = start.saturating_add(entry.duration_ms);
    let key = (entry.format.itag, entry.format.last_modified);
    let track = vars.buffered.entry(key).or_insert_with(|| BufferedTrack {
        format: entry.format.clone(),
        ranges: BTreeMap::new(),
    });
    match track.ranges.get_mut(&i64::from(sequence)) {
        Some((start_ms, end_ms)) => {
            *start_ms = (*start_ms).min(start);
            *end_ms = (*end_ms).max(end);
        }
        None => {
            track.ranges.insert(i64::from(sequence), (start, end));
        }
    }
}

/// The buffered range to advertise for one format (reference-client
/// shape): start time 0, duration = end time of the LAST CONTIGUOUS run
/// of delivered segments — never past a hole — with that run's first and
/// last segment indices. `None` when nothing (or nothing past time 0)
/// is buffered.
fn buffered_range(track: &BufferedTrack) -> Option<messages::BufferedRange> {
    let mut iter = track.ranges.iter();
    let (first_seq, (first_start, first_end)) = iter.next()?;
    let mut first_seq = *first_seq;
    let mut first_start = *first_start;
    let mut run_end = *first_end;
    let mut last_seq = first_seq;
    for (seq, (start, end)) in iter {
        if *start > run_end {
            // A hole: stop advertising at it.
            break;
        }
        run_end = run_end.max(*end);
        first_seq = first_seq.min(*seq);
        first_start = first_start.min(*start);
        last_seq = *seq;
    }
    // Only advertise a track we have actually buffered past time 0.
    if first_start != 0 || run_end <= 0 {
        return None;
    }
    Some(messages::BufferedRange {
        format: track.format.clone(),
        start_time_ms: 0,
        duration_ms: run_end,
        start_segment_index: Some(i32::try_from(first_seq).unwrap_or(1)),
        end_segment_index: Some(i32::try_from(last_seq).unwrap_or(1)),
    })
}

// ── The consumer side ────────────────────────────────────────────────

/// A running SABR session: the consumer's handle to the driver task.
///
/// Drop the session (or call [`SabrSession::close`]) to stop the driver.
pub struct SabrSession {
    pins: SabrPinHandle,
    rx: Option<mpsc::Receiver<SabrItem>>,
    control_tx: watch::Sender<Control>,
    terminal: Arc<std::sync::Mutex<Option<SabrError>>>,
    protection_statuses: Arc<std::sync::Mutex<Vec<i32>>>,
    server_wait: ServerWait,
    handle: Option<tokio::task::JoinHandle<()>>,
}

/// The formats the consumer is playing, per track type (yt-sabr-4d).
#[derive(Debug, Default, Clone)]
struct PinnedFormats {
    video: Option<FormatId>,
    audio: Option<FormatId>,
}

/// Cloneable handle that pins the session's active formats to the ones a
/// player actually requests. YouTube's SABR ABR otherwise ramps from its
/// cold-start format toward the state we report (measured 2026-12-06:
/// 243 → 271 while the manifest served 243), so a pinned format becomes
/// the active track (field 2) and drives the reported viewport,
/// resolution class and bandwidth estimate of the next playback request.
#[derive(Debug, Clone)]
pub struct SabrPinHandle {
    pinned: Arc<std::sync::Mutex<PinnedFormats>>,
    video_itags: Arc<Vec<i32>>,
    audio_itags: Arc<Vec<i32>>,
}

impl SabrPinHandle {
    fn new(input: &SabrStartInput) -> Self {
        Self {
            pinned: Arc::new(std::sync::Mutex::new(PinnedFormats::default())),
            video_itags: Arc::new(input.video_formats.iter().map(|f| f.itag).collect()),
            audio_itags: Arc::new(input.audio_formats.iter().map(|f| f.itag).collect()),
        }
    }

    /// Pin `format` as the active track of its type, replacing any earlier
    /// pin. A format the session was not started with is ignored. Takes
    /// effect on the next request.
    pub fn pin(&self, format: &FormatId) {
        self.set(format, true);
    }

    /// Pin `format` only when its track type has no pin yet: the session
    /// adopts YouTube's own cold-start choice (the first init it pushes)
    /// until a player pins what it actually plays.
    fn adopt(&self, format: &FormatId) {
        self.set(format, false);
    }

    fn set(&self, format: &FormatId, overwrite: bool) {
        let is_video = self.video_itags.contains(&format.itag);
        let is_audio = self.audio_itags.contains(&format.itag);
        if !is_video && !is_audio {
            return;
        }
        // A poisoned lock means a pin panicked mid-write: pinning is only
        // a steering hint, so skip it rather than trust the state.
        let Ok(mut pinned) = self.pinned.lock() else {
            return;
        };
        let slot = if is_video {
            &mut pinned.video
        } else {
            &mut pinned.audio
        };
        if overwrite || slot.is_none() {
            *slot = Some(format.clone());
        }
    }

    fn snapshot(&self) -> PinnedFormats {
        // Poisoned (see `set`): behave as unpinned.
        self.pinned
            .lock()
            .map(|pinned| pinned.clone())
            .unwrap_or_default()
    }
}

impl SabrSession {
    /// Start a session: validate the input, then spawn the driver task.
    /// Must be called from inside a tokio runtime. The transport is the
    /// caller's (so a caller can share a client pool); production callers
    /// use [`crate::transport::HttpSabrTransport`].
    pub fn start<T>(input: SabrStartInput, transport: T) -> Result<Self, SabrError>
    where
        T: SabrTransport + Send + Sync + 'static,
    {
        Self::start_with_assembly_cap(input, transport, DEFAULT_MAX_ASSEMBLING_BYTES)
    }

    /// [`Self::start`] with a cap on the bytes of all half-received
    /// segments together (default [`DEFAULT_MAX_ASSEMBLING_BYTES`]): a
    /// media part that would pass it ends the session with
    /// [`SabrError::SegmentTooLarge`]. A zero cap is rejected.
    pub fn start_with_assembly_cap<T>(
        input: SabrStartInput,
        transport: T,
        max_assembling_bytes: usize,
    ) -> Result<Self, SabrError>
    where
        T: SabrTransport + Send + Sync + 'static,
    {
        input.validate()?;
        if max_assembling_bytes == 0 {
            return Err(SabrError::InvalidInput(
                "the assembly cap must be positive".to_string(),
            ));
        }
        let (tx, rx) = mpsc::channel(MAX_QUEUED_ITEMS);
        let (control_tx, control_rx) = watch::channel(Control::Idle);
        let terminal = Arc::new(std::sync::Mutex::new(None));
        let protection_statuses = Arc::new(std::sync::Mutex::new(Vec::new()));
        let server_wait: ServerWait = Arc::new(std::sync::Mutex::new(None));
        let pins = SabrPinHandle::new(&input);
        let handle = tokio::spawn(run_driver(
            input,
            transport,
            tx,
            control_rx,
            Arc::clone(&terminal),
            DriverSetup {
                cells: SharedCells {
                    protection_statuses: Arc::clone(&protection_statuses),
                    server_wait: Arc::clone(&server_wait),
                },
                pins: pins.clone(),
                max_assembling_bytes,
            },
        ));
        Ok(Self {
            pins,
            rx: Some(rx),
            control_tx,
            terminal,
            protection_statuses,
            server_wait,
            handle: Some(handle),
        })
    }

    /// The next item, or `None` once the session has ended (after the
    /// [`SabrItem::EndOfStream`] item).
    pub async fn next_item(&mut self) -> Option<SabrItem> {
        match self.rx.as_mut() {
            Some(rx) => rx.recv().await,
            None => None,
        }
    }

    /// A handle that pins the active formats (see [`SabrPinHandle`]).
    pub fn pin_handle(&self) -> SabrPinHandle {
        self.pins.clone()
    }

    /// Ask the player to move to `milliseconds`: the driver abandons the
    /// current response, drops its buffer bookkeeping, and restarts the
    /// stream at that time.
    pub fn seek(&self, milliseconds: i64) {
        let _ = self.control_tx.send(Control::Seek(milliseconds));
    }

    /// Ask the driver to re-post its next request from the current
    /// serving frontier, as a playing client does when its buffer runs
    /// dry: the open response (if any) is abandoned, but the reported
    /// position and the buffer ranges are kept, so YouTube is asked to
    /// continue streaming from where we actually are.
    pub fn drive(&self) {
        let _ = self.control_tx.send(Control::Drive(None));
    }

    /// Like [`SabrSession::drive`], but the re-posted request reports
    /// `milliseconds` as the player position (the start of the segment the
    /// consumer is waiting for), as reference clients do per request. The
    /// buffer report is kept.
    pub fn drive_from(&self, milliseconds: i64) {
        let _ = self.control_tx.send(Control::Drive(Some(milliseconds)));
    }

    /// Why the session ended, once [`SabrItem::EndOfStream`] was seen.
    /// `None` means a clean end (the consumer closed it or the server
    /// closed the stream without an error part).
    pub fn terminal_error(&self) -> Option<SabrError> {
        crate::lock_or_recover(&self.terminal).clone()
    }

    /// Every `STREAM_PROTECTION_STATUS` (part 58) status value seen, in
    /// the order seen — diagnostics/evidence only, values only. A
    /// repeated `2` or a `3` is the PO-token wall.
    pub fn protection_status_values(&self) -> Vec<i32> {
        crate::lock_or_recover(&self.protection_statuses).clone()
    }

    /// The shared diagnostics cell itself (for wrappers that outlive the
    /// session, e.g. [`crate::stream::SabrStream`]).
    pub(crate) fn protection_status_handle(&self) -> Arc<std::sync::Mutex<Vec<i32>>> {
        Arc::clone(&self.protection_statuses)
    }

    /// The shared announced-wait cell (see [`ServerWait`]), for
    /// [`crate::stream::SabrStream`].
    pub(crate) fn server_wait_handle(&self) -> ServerWait {
        Arc::clone(&self.server_wait)
    }

    /// Stop the driver and wait for the task to finish.
    pub async fn close(mut self) {
        self.request_close();
        self.rx = None;
        if let Some(handle) = self.handle.take() {
            let _ = handle.await;
        }
    }

    /// Ask the driver to stop without waiting for it.
    pub fn request_close(&self) {
        let _ = self.control_tx.send(Control::Close);
    }
}

impl Drop for SabrSession {
    fn drop(&mut self) {
        self.request_close();
        if let Some(handle) = self.handle.take() {
            handle.abort();
        }
    }
}
