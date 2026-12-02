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

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

#[cfg(test)]
#[path = "session_tests.rs"]
pub(crate) mod session_tests;

use base64::Engine as _;
use futures_util::StreamExt;
use tokio::sync::mpsc;
use tokio::sync::watch;

use crate::messages::{
    self, ClientAbrState, ClientInfo, DecodedPart, FormatId, FormatInitializationMetadata,
    ProtectionState, StreamerContext, VISIBILITY_VISIBLE, VideoPlaybackAbrRequest, classify,
};
use crate::proto::ProtoError;
use crate::transport::{
    ACCEPT_CONTENT_TYPE, SabrQuery, SabrTransport, TransportError, USTREAMER_CONTENT_TYPE,
};
use crate::ump::{UmpError, UmpReader};

// ── Limits, all named ────────────────────────────────────────────────

/// How many redirect-without-media responses in a row are a loop. Real
/// rotation interleaves media; this only fires on a pathological server.
const MAX_CONSECUTIVE_REDIRECTS_WITHOUT_MEDIA: u32 = 3;
/// The longest backoff the server may ask us to wait, in milliseconds.
const MAX_BACKOFF_MS: i64 = 30_000;
/// Consecutive empty media parts before the stream is declared stalled.
const MAX_CONSECUTIVE_EMPTY_MEDIA: u32 = 3;
/// One assembled segment larger than this is protocol nonsense or a hostile
/// server; end the session.
const MAX_SEGMENT_DATA_BYTES: usize = 16 * 1024 * 1024;
/// Items buffered for the consumer before the driver feels backpressure.
const MAX_QUEUED_ITEMS: usize = 64;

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
/// The vendor `rustypipe` crate has an equivalent generator but keeps it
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
/// The numbers below are the wire values for the `clientName` enum. They
/// are UNVERIFIED: they come from the protocol research, not from a
/// request we captured. If YouTube starts rejecting sessions with
/// `Protection` or empty responses, these are the first suspects.
#[derive(Debug, Clone)]
pub struct SabrClientIdentity {
    client_info: ClientInfo,
}

impl SabrClientIdentity {
    /// The iOS client identity (numbers UNVERIFIED — see the note above).
    pub fn ios() -> Self {
        Self {
            client_info: ClientInfo {
                hl: "en".to_string(),
                device_make: "Apple".to_string(),
                device_model: "iPhone16,2".to_string(),
                client_name: 3,
                client_version: "19.45.4".to_string(),
                os_name: "iPhone".to_string(),
                os_version: "18.1.0".to_string(),
            },
        }
    }

    /// The mobile-web client identity (numbers UNVERIFIED — see the note
    /// above).
    pub fn mweb() -> Self {
        Self {
            client_info: ClientInfo {
                hl: "en".to_string(),
                device_make: String::new(),
                device_model: String::new(),
                client_name: 5,
                client_version: "2.20241120.03.00".to_string(),
                os_name: "Android".to_string(),
                os_version: "N/A".to_string(),
            },
        }
    }

    /// The client info these fields map to.
    fn to_client_info(&self) -> ClientInfo {
        self.client_info.clone()
    }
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
    /// A single segment exceeded [`MAX_SEGMENT_DATA_BYTES`].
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
    /// Re-issue the next request from the current serving frontier, as a
    /// playing client re-requests: the response is abandoned but buffer
    /// bookkeeping and the reported position are KEPT (unlike `Seek`,
    /// which restarts delivery and clears both).
    Drive,
    Close,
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
    /// The opaque player response context to echo, if any.
    player_response_context: Vec<u8>,
    /// Selected formats as wire ids.
    video_formats: Vec<FormatId>,
    audio_formats: Vec<FormatId>,
    /// The decoded ustreamer config bytes.
    ustreamer_config: Vec<u8>,
    /// A seek target for the next request, if one is pending.
    requested_start_ms: Option<i64>,
    /// furthest known media end time (our view of player time).
    player_time_ms: i64,
    /// Buffered ranges we have delivered, per format.
    buffered: Vec<(FormatId, i64, i64)>,
    /// Whether any format's init segment has been received: before the
    /// first init, requests stay PREPARATION-shaped (see `build_request`).
    init_seen: bool,
    /// Open media parts keyed by header id.
    assembling: HashMap<u64, Assembling>,
    /// Header id of the most recent non-init media part (MediaEnd has no
    /// id of its own, so this disambiguates).
    last_media_id: Option<u64>,
    /// Consecutive empty media parts.
    consecutive_empty_media: u32,
    /// Consecutive responses that redirected without delivering media.
    redirects_without_media: u32,
    /// Did the current response deliver any media yet.
    response_delivered_media: bool,
    /// Count of each part type observed, for diagnostics.
    observed: BTreeMap<u32, u64>,
}

impl DriverVars {
    fn new(input: &SabrStartInput, config: Vec<u8>) -> Self {
        Self {
            url: input.url.clone(),
            cpn: new_content_playback_nonce(),
            rn: 0,
            playback_cookie: Vec::new(),
            po_token: input.po_token.clone().unwrap_or_default(),
            client_info: input.identity.to_client_info(),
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
            ustreamer_config: config,
            requested_start_ms: None,
            init_seen: false,
            player_time_ms: 0,
            buffered: Vec::new(),
            assembling: HashMap::new(),
            last_media_id: None,
            consecutive_empty_media: 0,
            redirects_without_media: 0,
            response_delivered_media: false,
            observed: BTreeMap::new(),
        }
    }

    /// Reset everything a seek invalidates. Init segments stay valid: the
    /// player keeps them across a seek.
    fn apply_seek(&mut self, milliseconds: i64) {
        self.requested_start_ms = Some(milliseconds.max(0));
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

/// Build the next request body: our ABR state plus the selected formats,
/// the config, and the streamer context with identity, cookie and token.
fn build_request(vars: &mut DriverVars) -> Vec<u8> {
    // A request without `media_start_time_ms` is a PREPARATION: it is the
    // only shape measured to make YouTube push FORMAT_INITIALIZATION_
    // METADATA + the init segment (live captures 2026-12-02; sending the
    // field on the first request turned those pushes off entirely).
    // Once the session has received inits, every request continues to
    // carry our frontier — and it must carry it EXPLICITLY even at 0:
    // omitting the field makes the request look like another
    // PREPARATION, and YouTube then pushes prep parts and no media
    // (live-measured 2026-12-02, two runs silent at the cold start).
    let media_start_time_ms = vars
        .requested_start_ms
        .take()
        .or_else(|| vars.init_seen.then_some(vars.player_time_ms.max(0)));
    let buffered_ranges = vars
        .buffered
        .iter()
        .map(|(format, start, end)| messages::BufferedRange {
            format: format.clone(),
            start_time_ms: *start,
            duration_ms: (*end - *start).max(0),
            start_segment_index: None,
            end_segment_index: None,
        })
        .collect();
    let mut sabr_contexts = Vec::new();
    if !vars.player_response_context.is_empty() {
        sabr_contexts.push(messages::SabrContext {
            context_type: PLAYER_RESPONSE_CONTEXT_TYPE,
            value: vars.player_response_context.clone(),
        });
    }
    let request = VideoPlaybackAbrRequest {
        client_abr_state: Some(ClientAbrState {
            player_time_ms: vars.player_time_ms,
            visibility: VISIBILITY_VISIBLE,
            ..Default::default()
        }),
        buffered_ranges,
        media_start_time_ms,
        video_playback_ustreamer_config: vars.ustreamer_config.clone(),
        selected_video_format_ids: vars.video_formats.clone(),
        selected_audio_format_ids: vars.audio_formats.clone(),
        streamer_context: Some(StreamerContext {
            client_info: Some(vars.client_info.clone()),
            po_token: vars.po_token.clone(),
            playback_cookie: vars.playback_cookie.clone(),
            sabr_contexts,
            unsent_sabr_context_types: Vec::new(),
        }),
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
) {
    let config = match decode_ustreamer_config(&input.ustreamer_config) {
        Ok(config) => config,
        Err(error) => {
            finish(&tx, &terminal, Some(error));
            return;
        }
    };
    let mut vars = DriverVars::new(&input, config);
    loop {
        // Consumer steering takes priority over everything else.
        match *control_rx.borrow_and_update() {
            Control::Close => break,
            Control::Seek(ms) => vars.apply_seek(ms),
            // A pending drive needs no bookkeeping: this very iteration
            // of the loop re-posts the request from the current frontier.
            Control::Idle | Control::Drive => {}
        }
        vars.response_delivered_media = false;
        let outcome = stream_one_response(&transport, &mut vars, &mut control_rx, &tx).await;
        if let Err(error) = outcome {
            finish(&tx, &terminal, Some(error));
            return;
        }
        if !vars.response_delivered_media {
            if vars.redirects_without_media >= MAX_CONSECUTIVE_REDIRECTS_WITHOUT_MEDIA {
                finish(&tx, &terminal, Some(SabrError::RedirectLoop));
                return;
            }
            vars.redirects_without_media += 1;
        } else {
            vars.redirects_without_media = 0;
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
    // The consumer may already be gone; nothing to do about that.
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
    let body = build_request(vars);
    let query = SabrQuery::new(vars.cpn.clone(), vars.next_rn());
    let response = transport
        .post(vars.url.clone(), &query, body)
        .await
        .map_err(|e| transport_error(&e))?;
    if !is_ump_content_type(response.content_type.as_deref()) {
        return Err(SabrError::WrongContentType(
            response.content_type.unwrap_or_default(),
        ));
    }

    let mut reader = UmpReader::new();
    let mut body = response.body;
    let mut backoff_ms: Option<i64> = None;
    let mut redirect_seen = false;
    'response: loop {
        let chunk = tokio::select! {
            changed = control_rx.changed() => {
                if changed.is_err() {
                    // The session handle is gone; nobody to steer.
                    break 'response;
                }
                match *control_rx.borrow_and_update() {
                    Control::Seek(ms) => {
                        vars.apply_seek(ms);
                        return Ok(());
                    }
                    Control::Drive => {
                        // Abandon this silent response and re-post from
                        // the frontier: buffer report and position stay,
                        // so the next request looks like a playing
                        // client asking for more ahead of its position.
                        return Ok(());
                    }
                    Control::Close => return Ok(()),
                    Control::Idle => continue 'response,
                }
            }
            next = body.next() => next,
        };
        let Some(chunk) = chunk else { break 'response };
        let bytes = chunk.map_err(|e| transport_error(&e))?;
        reader.feed(&bytes).map_err(|e| parse_error(&e))?;
        while let Some(part) = reader.next_part().map_err(|e| parse_error(&e))? {
            vars.observed
                .entry(part.part_type)
                .and_modify(|n| *n += 1)
                .or_insert(1);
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
                DecodedPart::SabrRedirect(redirect) => match rotate_url(&vars.url, &redirect.url) {
                    Some(next) => {
                        vars.url = next;
                        redirect_seen = true;
                        PartAction::Rotate
                    }
                    None => PartAction::End(SabrError::Parse(
                        "the redirect target is not an https URL".to_string(),
                    )),
                },
                other => handle_part(other, vars, tx).await?,
            };
            match action {
                PartAction::Continue => {}
                PartAction::Rotate => {
                    // A redirect ends this response: the new URL takes over
                    // for the next request.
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
        // Sleep the backoff, but wake early if the consumer steers.
        tokio::select! {
            _ = tokio::time::sleep(std::time::Duration::from_millis(ms as u64)) => {}
            changed = control_rx.changed() => {
                if changed.is_ok() {
                    let _ = control_rx.borrow_and_update();
                }
            }
        }
    }
    let _ = redirect_seen;
    Ok(())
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
            let entry = Assembling {
                format: FormatId {
                    itag: header.itag,
                    last_modified: header.last_modified,
                    xtags: header.xtags.clone(),
                },
                is_initialization: is_init,
                sequence_number: Some(header.sequence_number),
                start_ms: header.resolved_start_ms(),
                duration_ms: header.resolved_duration_ms(),
                bitrate_bps: header.bitrate_bps,
                start_byte_range: header.start_byte_range,
                data: Vec::new(),
            };
            vars.assembling.insert(header.header_id, entry);
            Ok(PartAction::Continue)
        }
        DecodedPart::Media { header_id, bytes } => {
            let id = u64::from(header_id);
            let Some(entry) = vars.assembling.get_mut(&id) else {
                // A media part with no open header: ignore it (the count
                // of unknown/orphan parts is kept by the caller).
                return Ok(PartAction::Continue);
            };
            if entry.data.len() + bytes.len() > MAX_SEGMENT_DATA_BYTES {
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
            if entry.is_initialization {
                vars.init_seen = true;
            }
            if !entry.is_initialization {
                vars.player_time_ms = vars.player_time_ms.max(entry.start_ms + entry.duration_ms);
                record_buffered(vars, &entry);
            }
            vars.response_delivered_media = true;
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
            if tx.send(SabrItem::FormatInitialization(fim)).await.is_err() {
                return Ok(PartAction::End(SabrError::InvalidInput(
                    "the consumer hung up".to_string(),
                )));
            }
            Ok(PartAction::Continue)
        }
        DecodedPart::StreamProtectionStatus(status) => match status.state() {
            ProtectionState::Ok => Ok(PartAction::Continue),
            ProtectionState::AttestationPending | ProtectionState::Protected => {
                Ok(PartAction::End(SabrError::Protection {
                    status: status.status,
                    max_retries: status.max_retries,
                }))
            }
            // Any status we do not know: pass it through and let the
            // stream prove whether it really works.
            ProtectionState::Unknown(_) => Ok(PartAction::Continue),
        },
        DecodedPart::SabrError(error) => Ok(PartAction::End(SabrError::Server {
            error_type: error.error_type,
            code: error.code,
        })),
        DecodedPart::ReloadPlayerResponse => Ok(PartAction::End(SabrError::ReloadRequired)),
        DecodedPart::NextRequestPolicy(_) | DecodedPart::SabrRedirect(_) => {
            // Handled by the caller before reaching here.
            Ok(PartAction::Continue)
        }
        // Live metadata, context updates and anything unknown: observed
        // and ignored; the count already happened in the caller.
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

/// Merge a delivered media range into the per-format buffer we report.
fn record_buffered(vars: &mut DriverVars, entry: &Assembling) {
    let start = entry.start_ms;
    let end = start + entry.duration_ms;
    let key = (entry.format.itag, entry.format.last_modified);
    if let Some(existing) = vars
        .buffered
        .iter_mut()
        .find(|(format, _, _)| (format.itag, format.last_modified) == key)
        && start <= existing.2
    {
        existing.1 = existing.1.min(start);
        existing.2 = existing.2.max(end);
        return;
    }
    vars.buffered.push((entry.format.clone(), start, end));
}

// ── The consumer side ────────────────────────────────────────────────

/// A running SABR session: the consumer's handle to the driver task.
///
/// Drop the session (or call [`SabrSession::close`]) to stop the driver.
pub struct SabrSession {
    rx: Option<mpsc::Receiver<SabrItem>>,
    control_tx: watch::Sender<Control>,
    terminal: Arc<std::sync::Mutex<Option<SabrError>>>,
    handle: Option<tokio::task::JoinHandle<()>>,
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
        input.validate()?;
        let (tx, rx) = mpsc::channel(MAX_QUEUED_ITEMS);
        let (control_tx, control_rx) = watch::channel(Control::Idle);
        let terminal = Arc::new(std::sync::Mutex::new(None));
        let handle = tokio::spawn(run_driver(
            input,
            transport,
            tx,
            control_rx,
            Arc::clone(&terminal),
        ));
        Ok(Self {
            rx: Some(rx),
            control_tx,
            terminal,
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
        let _ = self.control_tx.send(Control::Drive);
    }

    /// Why the session ended, once [`SabrItem::EndOfStream`] was seen.
    /// `None` means a clean end (the consumer closed it or the server
    /// closed the stream without an error part).
    pub fn terminal_error(&self) -> Option<SabrError> {
        match self.terminal.lock() {
            Ok(slot) => slot.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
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
