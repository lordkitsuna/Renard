//! SABR protobuf message layouts: the request we build
//! (`VideoPlaybackAbrRequest`) and the response payloads carried inside
//! UMP parts.
//!
//! Field numbers were verified against YouTube's own generated protobuf
//! classes (`googlevideo` npm package 5.0.1) and cross-checked against
//! PipePipeExtractor's `SabrProto.java`; the tables (including the two
//! UNVERIFIED fields) live in `docs/inventory/sabr-wire.md`. Encoding
//! follows proto3 implicit presence: fields left at their default
//! (zero, empty, `None`) are not emitted.

use std::fmt;

use bytes::Bytes;

use crate::proto::{self, ProtoError, Reader, Value, expect_bytes, expect_varint, varint_to_i64};

/// `visibility` value meaning the player is visible.
pub const VISIBILITY_VISIBLE: i32 = 1;

/// Wire field numbers of the SABR messages (public so tests and tooling
/// can build payloads without duplicating the layout; see
/// `docs/inventory/sabr-wire.md` for the tables they implement).
pub mod wire {
    /// `VideoPlaybackAbrRequest` fields.
    pub mod request {
        /// `streamerContext` (message).
        pub const STREAMER_CONTEXT: u32 = 19;
    }

    /// `StreamerContext` fields.
    pub mod streamer_context {
        /// `clientInfo` (message).
        pub const CLIENT_INFO: u32 = 1;
        /// `poToken` (bytes).
        pub const PO_TOKEN: u32 = 2;
        /// `playbackCookie` (bytes).
        pub const PLAYBACK_COOKIE: u32 = 3;
    }
}

/// Protobuf field numbers used below (verified per `sabr-wire.md`).
mod field {
    // VideoPlaybackAbrRequest
    pub const ABR_CLIENT_STATE: u32 = 1;
    pub const ABR_INITIALIZATION_FORMAT_IDS: u32 = 2;
    pub const ABR_BUFFERED_RANGES: u32 = 3;
    pub const ABR_MEDIA_START_TIME_MS: u32 = 4;
    pub const ABR_USTREAMER_CONFIG: u32 = 5;
    pub const ABR_SELECTED_AUDIO_FORMAT_IDS: u32 = 16;
    pub const ABR_SELECTED_VIDEO_FORMAT_IDS: u32 = 17;
    pub const ABR_SELECTED_CAPTION_FORMAT_IDS: u32 = 18;
    pub const ABR_STREAMER_CONTEXT: u32 = 19;
    pub const ABR_LAST_VIDEO_ITAG: u32 = 22;
    pub const ABR_LAST_AUDIO_ITAG: u32 = 23;
    // FormatId (misc/common.proto)
    pub const FORMAT_ITAG: u32 = 1;
    pub const FORMAT_LAST_MODIFIED: u32 = 2;
    pub const FORMAT_XTAGS: u32 = 3;
    // StreamerContext
    pub const CONTEXT_CLIENT_INFO: u32 = 1;
    pub const CONTEXT_PO_TOKEN: u32 = 2;
    pub const CONTEXT_PLAYBACK_COOKIE: u32 = 3;
    pub const CONTEXT_SABR_CONTEXTS: u32 = 5;
    pub const CONTEXT_UNSENT_CONTEXT_TYPES: u32 = 6;
    // StreamerContext.ClientInfo
    pub const CLIENT_INFO_HL: u32 = 1;
    pub const CLIENT_INFO_DEVICE_MAKE: u32 = 12;
    pub const CLIENT_INFO_DEVICE_MODEL: u32 = 13;
    pub const CLIENT_INFO_CLIENT_NAME: u32 = 16;
    pub const CLIENT_INFO_CLIENT_VERSION: u32 = 17;
    pub const CLIENT_INFO_OS_NAME: u32 = 18;
    pub const CLIENT_INFO_OS_VERSION: u32 = 19;
    // StreamerContext.SabrContext
    pub const SABR_CONTEXT_TYPE: u32 = 1;
    pub const SABR_CONTEXT_VALUE: u32 = 2;
    // ClientAbrState
    pub const STATE_VIEWPORT_WIDTH: u32 = 18;
    pub const STATE_VIEWPORT_HEIGHT: u32 = 19;
    /// `stickyResolution` (verified: googlevideo 5.0.1
    /// `video_streaming/client_abr_state.js`, field 21).
    pub const STATE_STICKY_RESOLUTION: u32 = 21;
    pub const STATE_BANDWIDTH_ESTIMATE: u32 = 23;
    pub const STATE_PLAYER_TIME_MS: u32 = 28;
    pub const STATE_VISIBILITY: u32 = 34;
    pub const STATE_PLAYBACK_RATE: u32 = 35;
    pub const STATE_ENABLED_TRACK_TYPES: u32 = 40;
    pub const STATE_DRC_ENABLED: u32 = 46;
    pub const STATE_AUDIO_TRACK_ID: u32 = 69;
    // UNVERIFIED: present in PipePipe's SabrProto.java only, not in the
    // googlevideo 5.0.1 generated classes. Harmless to omit.
    pub const STATE_BYTE_BUDGET_AUDIO: u32 = 74;
    // UNVERIFIED, same as STATE_BYTE_BUDGET_AUDIO.
    pub const STATE_BYTE_BUDGET_VIDEO: u32 = 75;
    // BufferedRange
    pub const BUFFERED_FORMAT: u32 = 1;
    pub const BUFFERED_START_TIME_MS: u32 = 2;
    pub const BUFFERED_DURATION_MS: u32 = 3;
    pub const BUFFERED_START_SEGMENT_INDEX: u32 = 4;
    pub const BUFFERED_END_SEGMENT_INDEX: u32 = 5;
    // SabrMediaHeader (media_header.proto)
    pub const HEADER_HEADER_ID: u32 = 1;
    pub const HEADER_VIDEO_ID: u32 = 2;
    pub const HEADER_ITAG: u32 = 3;
    pub const HEADER_LAST_MODIFIED: u32 = 4;
    pub const HEADER_XTAGS: u32 = 5;
    pub const HEADER_START_BYTE_RANGE: u32 = 6;
    pub const HEADER_COMPRESSION_TYPE: u32 = 7;
    pub const HEADER_IS_INIT_SEGMENT: u32 = 8;
    pub const HEADER_SEQUENCE_NUMBER: u32 = 9;
    pub const HEADER_BITRATE_BPS: u32 = 10;
    pub const HEADER_START_MS: u32 = 11;
    pub const HEADER_DURATION_MS: u32 = 12;
    pub const HEADER_FORMAT_ID: u32 = 13;
    pub const HEADER_SEGMENT_LENGTH_BYTES: u32 = 14;
    pub const HEADER_TIME_RANGE: u32 = 15;
    // NextRequestPolicy
    pub const POLICY_BACKOFF_MS: u32 = 4;
    pub const POLICY_PLAYBACK_COOKIE: u32 = 7;
    // StreamProtectionStatus
    pub const PROTECTION_STATUS: u32 = 1;
    pub const PROTECTION_MAX_RETRIES: u32 = 2;
    // SabrRedirect
    pub const REDIRECT_URL: u32 = 1;
    // SabrContextUpdate (googlevideo `sabr_context_update.proto`)
    pub const CONTEXT_UPDATE_TYPE: u32 = 1;
    pub const CONTEXT_UPDATE_VALUE: u32 = 3;
    pub const CONTEXT_UPDATE_SEND_BY_DEFAULT: u32 = 4;
    pub const CONTEXT_UPDATE_WRITE_POLICY: u32 = 5;
    // SabrContextSendingPolicy
    pub const SENDING_POLICY_START: u32 = 1;
    pub const SENDING_POLICY_STOP: u32 = 2;
    pub const SENDING_POLICY_DISCARD: u32 = 3;
    // SabrError
    pub const ERROR_TYPE: u32 = 1;
    pub const ERROR_CODE: u32 = 2;
    // FormatInitializationMetadata
    pub const FIM_VIDEO_ID: u32 = 1;
    pub const FIM_FORMAT: u32 = 2;
    pub const FIM_END_TIME_MS: u32 = 3;
    pub const FIM_END_SEGMENT_NUM: u32 = 4;
    pub const FIM_MIME_TYPE: u32 = 5;
    pub const FIM_INIT_SEGMENT_RANGE: u32 = 6;
    pub const FIM_INDEX_RANGE: u32 = 7;
    pub const FIM_END_TIME_TICKS: u32 = 9;
    pub const FIM_END_TIME_TIMESCALE: u32 = 10;
}

/// Length-prefix widths of the browser's encoder (capture 2026-12-24,
/// every request alike): request-level and context messages take 3 bytes,
/// a format's xtags 2; strings, opaque bytes and the small state blocks
/// stay minimal.
pub(crate) const BROWSER_MESSAGE_WIDTH: usize = 3;
const BROWSER_XTAGS_WIDTH: usize = 2;

/// Writes one nested `FormatId` field, in the browser's encoding when
/// `browser` is set.
fn put_format_styled(writer: &mut proto::Writer, number: u32, format: &FormatId, browser: bool) {
    let mut child = proto::Writer::new();
    if browser {
        if format.itag != 0 {
            child.put_int32(field::FORMAT_ITAG, format.itag);
        }
        if format.last_modified != 0 {
            child.put_varint(field::FORMAT_LAST_MODIFIED, format.last_modified);
        }
        if !format.xtags.is_empty() {
            child.put_bytes_padded(
                field::FORMAT_XTAGS,
                format.xtags.as_bytes(),
                BROWSER_XTAGS_WIDTH,
            );
        }
        writer.put_message_padded(number, &child, BROWSER_MESSAGE_WIDTH);
    } else {
        format.to_writer(&mut child);
        writer.put_message(number, &child);
    }
}

/// A message field, with the browser's padded length when `browser`.
fn put_message_styled(
    writer: &mut proto::Writer,
    number: u32,
    child: &proto::Writer,
    browser: bool,
) {
    if browser {
        writer.put_message_padded(number, child, BROWSER_MESSAGE_WIDTH);
    } else {
        writer.put_message(number, child);
    }
}

/// Reads every field of an encoded message and hands it to `on_field`;
/// unknown fields are ignored, malformed input returns the error.
fn read_fields<F>(bytes: &[u8], mut on_field: F) -> Result<(), ProtoError>
where
    F: FnMut(u32, &Value<'_>) -> Result<(), ProtoError>,
{
    let reader = Reader::new(bytes);
    for item in reader {
        let (number, value) = item?;
        on_field(number, &value)?;
    }
    Ok(())
}

/// Lenient UTF-8: response text fields are decoded lossily rather than
/// failing the whole message on invalid bytes.
fn lossy_string(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// A format selector: itag + last-modified time + xtags, as it appears
/// in requests and in `FormatInitializationMetadata`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FormatId {
    /// Format itag.
    pub itag: i32,
    /// Format last-modified time (seconds).
    pub last_modified: u64,
    /// Space-separated xtags (empty when absent).
    pub xtags: String,
}

impl FormatId {
    /// Encodes this format id.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut writer = proto::Writer::new();
        self.to_writer(&mut writer);
        writer.into_bytes()
    }

    fn to_writer(&self, writer: &mut proto::Writer) {
        if self.itag != 0 {
            writer.put_int32(field::FORMAT_ITAG, self.itag);
        }
        if self.last_modified != 0 {
            writer.put_varint(field::FORMAT_LAST_MODIFIED, self.last_modified);
        }
        if !self.xtags.is_empty() {
            writer.put_string(field::FORMAT_XTAGS, &self.xtags);
        }
    }

    /// Decodes a format id.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut itag = None;
        let mut last_modified = None;
        let mut xtags = None;
        read_fields(bytes, |number, value| match number {
            field::FORMAT_ITAG => {
                itag = Some(varint_to_i64(expect_varint(number, value)?) as i32);
                Ok(())
            }
            field::FORMAT_LAST_MODIFIED => {
                last_modified = Some(expect_varint(number, value)?);
                Ok(())
            }
            field::FORMAT_XTAGS => {
                xtags = Some(lossy_string(expect_bytes(number, value)?));
                Ok(())
            }
            _ => Ok(()),
        })?;
        Ok(Self {
            itag: itag.unwrap_or_default(),
            last_modified: last_modified.unwrap_or_default(),
            xtags: xtags.unwrap_or_default(),
        })
    }
}

/// Client identification inside a [`StreamerContext`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClientInfo {
    /// UI language, e.g. `"en"`.
    pub hl: String,
    /// Device make, e.g. `"Apple"`.
    pub device_make: String,
    /// Device model, e.g. `"iPhone"`.
    pub device_model: String,
    /// Numeric client name (e.g. the MWEB client number).
    pub client_name: i32,
    /// Client version string.
    pub client_version: String,
    /// OS name, e.g. `"iOS"`.
    pub os_name: String,
    /// OS version string.
    pub os_version: String,
}

impl ClientInfo {
    fn to_writer(&self, writer: &mut proto::Writer) {
        if !self.hl.is_empty() {
            writer.put_string(field::CLIENT_INFO_HL, &self.hl);
        }
        if !self.device_make.is_empty() {
            writer.put_string(field::CLIENT_INFO_DEVICE_MAKE, &self.device_make);
        }
        if !self.device_model.is_empty() {
            writer.put_string(field::CLIENT_INFO_DEVICE_MODEL, &self.device_model);
        }
        if self.client_name != 0 {
            writer.put_int32(field::CLIENT_INFO_CLIENT_NAME, self.client_name);
        }
        if !self.client_version.is_empty() {
            writer.put_string(field::CLIENT_INFO_CLIENT_VERSION, &self.client_version);
        }
        if !self.os_name.is_empty() {
            writer.put_string(field::CLIENT_INFO_OS_NAME, &self.os_name);
        }
        if !self.os_version.is_empty() {
            writer.put_string(field::CLIENT_INFO_OS_VERSION, &self.os_version);
        }
    }
}

/// One active SABR context echoed back by the server.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SabrContext {
    /// Context type number (assigned by the server).
    pub context_type: i32,
    /// Opaque context value.
    pub value: Vec<u8>,
}

impl SabrContext {
    fn to_writer(&self, writer: &mut proto::Writer) {
        if self.context_type != 0 {
            writer.put_int32(field::SABR_CONTEXT_TYPE, self.context_type);
        }
        if !self.value.is_empty() {
            writer.put_bytes(field::SABR_CONTEXT_VALUE, &self.value);
        }
    }
}

/// Per-session context sent with every `VideoPlaybackAbrRequest`. Its
/// `Debug` names the sizes of the token and the cookie, never their bytes.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct StreamerContext {
    /// Client identification.
    pub client_info: Option<ClientInfo>,
    /// Proof-of-origin token bytes (absent when we have no token).
    pub po_token: Vec<u8>,
    /// Opaque playback cookie echoed from `NEXT_REQUEST_POLICY`.
    pub playback_cookie: Vec<u8>,
    /// Active SABR contexts the server must keep sending.
    pub sabr_contexts: Vec<SabrContext>,
    /// Context types we have not sent yet.
    pub unsent_sabr_context_types: Vec<i32>,
}

impl StreamerContext {
    /// Encodes this streamer context.
    pub fn to_bytes(&self) -> Vec<u8> {
        self.to_bytes_styled(false)
    }

    /// Encodes it, in the browser's encoding when `browser` is set.
    fn to_bytes_styled(&self, browser: bool) -> Vec<u8> {
        let mut writer = proto::Writer::new();
        if let Some(client_info) = &self.client_info {
            let mut child = proto::Writer::new();
            client_info.to_writer(&mut child);
            put_message_styled(&mut writer, field::CONTEXT_CLIENT_INFO, &child, browser);
        }
        if !self.po_token.is_empty() {
            writer.put_bytes(field::CONTEXT_PO_TOKEN, &self.po_token);
        }
        if !self.playback_cookie.is_empty() {
            writer.put_bytes(field::CONTEXT_PLAYBACK_COOKIE, &self.playback_cookie);
        }
        for context in &self.sabr_contexts {
            let mut child = proto::Writer::new();
            context.to_writer(&mut child);
            put_message_styled(&mut writer, field::CONTEXT_SABR_CONTEXTS, &child, browser);
        }
        for context_type in &self.unsent_sabr_context_types {
            writer.put_int32(field::CONTEXT_UNSENT_CONTEXT_TYPES, *context_type);
        }
        writer.into_bytes()
    }

    /// Decodes a `StreamerContext` (used to verify echoed request bodies in
    /// tests and by tooling; the session itself only writes one).
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut context = Self::default();
        read_fields(bytes, |number, value| {
            match number {
                field::CONTEXT_CLIENT_INFO => {
                    let inner = expect_bytes(number, value)?;
                    let mut info = ClientInfo::default();
                    read_fields(inner, |number, value| {
                        match number {
                            field::CLIENT_INFO_HL => {
                                info.hl = lossy_string(expect_bytes(number, value)?)
                            }
                            field::CLIENT_INFO_DEVICE_MAKE => {
                                info.device_make = lossy_string(expect_bytes(number, value)?);
                            }
                            field::CLIENT_INFO_DEVICE_MODEL => {
                                info.device_model = lossy_string(expect_bytes(number, value)?);
                            }
                            field::CLIENT_INFO_CLIENT_NAME => {
                                info.client_name =
                                    varint_to_i64(expect_varint(number, value)?) as i32;
                            }
                            field::CLIENT_INFO_CLIENT_VERSION => {
                                info.client_version = lossy_string(expect_bytes(number, value)?);
                            }
                            field::CLIENT_INFO_OS_NAME => {
                                info.os_name = lossy_string(expect_bytes(number, value)?);
                            }
                            field::CLIENT_INFO_OS_VERSION => {
                                info.os_version = lossy_string(expect_bytes(number, value)?);
                            }
                            _ => {}
                        }
                        Ok(())
                    })?;
                    context.client_info = Some(info);
                }
                field::CONTEXT_PO_TOKEN => {
                    context.po_token = expect_bytes(number, value)?.to_vec();
                }
                field::CONTEXT_PLAYBACK_COOKIE => {
                    context.playback_cookie = expect_bytes(number, value)?.to_vec();
                }
                _ => {}
            }
            Ok(())
        })?;
        Ok(context)
    }
}

/// One buffered range of one format, as reported by the player.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BufferedRange {
    /// Format the buffer belongs to.
    pub format: FormatId,
    /// Buffer start in media time (ms).
    pub start_time_ms: i64,
    /// Buffer length (ms).
    pub duration_ms: i64,
    /// First buffered segment index (when known).
    pub start_segment_index: Option<i32>,
    /// Last buffered segment index (when known).
    pub end_segment_index: Option<i32>,
}

impl BufferedRange {
    fn to_writer(&self, writer: &mut proto::Writer, browser: bool) {
        put_format_styled(writer, field::BUFFERED_FORMAT, &self.format, browser);
        if self.start_time_ms != 0 {
            writer.put_int64(field::BUFFERED_START_TIME_MS, self.start_time_ms);
        }
        if self.duration_ms != 0 {
            writer.put_int64(field::BUFFERED_DURATION_MS, self.duration_ms);
        }
        if let Some(index) = self.start_segment_index {
            writer.put_int32(field::BUFFERED_START_SEGMENT_INDEX, index);
        }
        if let Some(index) = self.end_segment_index {
            writer.put_int32(field::BUFFERED_END_SEGMENT_INDEX, index);
        }
    }
}

/// The player's adaptive-bitrate state reported with each request.
#[derive(Debug, Clone, PartialEq)]
pub struct ClientAbrState {
    /// Player viewport width (px).
    pub viewport_width: i32,
    /// Player viewport height (px).
    pub viewport_height: i32,
    /// Reported resolution class (`stickyResolution`): the selected video
    /// format's height, at least 360 when a video format exists
    /// (reference-client behaviour; 0 omits the field).
    pub sticky_resolution: i32,
    /// Bandwidth estimate (bytes/s).
    pub bandwidth_estimate: i64,
    /// Current playback position (ms).
    pub player_time_ms: i64,
    /// Player visibility ([`VISIBILITY_VISIBLE`]).
    pub visibility: i32,
    /// Playback rate (1.0 normal).
    pub playback_rate: f32,
    /// Bitfield of enabled track types (video / audio / captions).
    pub enabled_track_types: i32,
    /// Dynamic range compression enabled.
    pub drc_enabled: bool,
    /// Selected audio track id (empty when default).
    pub audio_track_id: String,
    /// UNVERIFIED (PipePipe only): audio buffer byte budget.
    pub byte_budget_audio_bytes: i64,
    /// UNVERIFIED (PipePipe only): video buffer byte budget.
    pub byte_budget_video_bytes: i64,
    /// sabr-web-3: the desktop browser's extra fields. With them the
    /// state is written in the browser's layout
    /// ([`crate::browser_state`]): the byte budgets, visibility and
    /// playback rate above are then not sent.
    pub browser: Option<crate::browser_state::BrowserAbrState>,
}

impl Default for ClientAbrState {
    fn default() -> Self {
        Self {
            viewport_width: 0,
            viewport_height: 0,
            sticky_resolution: 0,
            bandwidth_estimate: 0,
            player_time_ms: 0,
            visibility: 0,
            playback_rate: 1.0,
            enabled_track_types: 0,
            drc_enabled: false,
            audio_track_id: String::new(),
            byte_budget_audio_bytes: 0,
            byte_budget_video_bytes: 0,
            browser: None,
        }
    }
}

impl ClientAbrState {
    fn to_writer(&self, writer: &mut proto::Writer) {
        if let Some(browser) = &self.browser {
            browser.write_state(self, writer);
            return;
        }
        if self.viewport_width != 0 {
            writer.put_int32(field::STATE_VIEWPORT_WIDTH, self.viewport_width);
        }
        if self.viewport_height != 0 {
            writer.put_int32(field::STATE_VIEWPORT_HEIGHT, self.viewport_height);
        }
        if self.sticky_resolution != 0 {
            writer.put_int32(field::STATE_STICKY_RESOLUTION, self.sticky_resolution);
        }
        if self.bandwidth_estimate != 0 {
            writer.put_int64(field::STATE_BANDWIDTH_ESTIMATE, self.bandwidth_estimate);
        }
        if self.player_time_ms != 0 {
            writer.put_int64(field::STATE_PLAYER_TIME_MS, self.player_time_ms);
        }
        if self.visibility != 0 {
            writer.put_int32(field::STATE_VISIBILITY, self.visibility);
        }
        if self.playback_rate != 0.0 {
            writer.put_float(field::STATE_PLAYBACK_RATE, self.playback_rate);
        }
        if self.enabled_track_types != 0 {
            writer.put_int32(field::STATE_ENABLED_TRACK_TYPES, self.enabled_track_types);
        }
        if self.drc_enabled {
            writer.put_bool(field::STATE_DRC_ENABLED, self.drc_enabled);
        }
        if !self.audio_track_id.is_empty() {
            writer.put_string(field::STATE_AUDIO_TRACK_ID, &self.audio_track_id);
        }
        if self.byte_budget_audio_bytes != 0 {
            writer.put_int64(field::STATE_BYTE_BUDGET_AUDIO, self.byte_budget_audio_bytes);
        }
        if self.byte_budget_video_bytes != 0 {
            writer.put_int64(field::STATE_BYTE_BUDGET_VIDEO, self.byte_budget_video_bytes);
        }
    }
}

/// The full SABR request body (`Content-Type: application/x-protobuf`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct VideoPlaybackAbrRequest {
    /// Player state for this request.
    pub client_abr_state: Option<ClientAbrState>,
    /// Field 2 (`initializationFormatIds`): the formats the server should
    /// treat as ours. A PREPARATION request leaves it empty (no selected
    /// tracks); a playback request declares the ACTIVE audio + video
    /// format ids here — at most one of each, never the same itag twice
    /// (reference-client behaviour; fields 16/17 stay "preferred").
    pub initialization_format_ids: Vec<FormatId>,
    /// Currently buffered ranges.
    pub buffered_ranges: Vec<BufferedRange>,
    /// Media start time for this request (ms). Presence matters: a
    /// request WITHOUT it is a PREPARATION (init/index push only,
    /// live-measured 2026-12-02); one WITH it — even an explicit `Some(0)`
    /// — is an ACTIVE playback request that asks YouTube to stream media
    /// from that time.
    pub media_start_time_ms: Option<i64>,
    /// The `videoPlaybackUstreamerConfig` blob from the player response,
    /// echoed back unchanged.
    pub video_playback_ustreamer_config: Vec<u8>,
    /// Preferred audio format ids.
    pub selected_audio_format_ids: Vec<FormatId>,
    /// Preferred video format ids.
    pub selected_video_format_ids: Vec<FormatId>,
    /// Preferred caption format ids.
    pub selected_caption_format_ids: Vec<FormatId>,
    /// Session context (client info, cookies, poToken).
    pub streamer_context: Option<StreamerContext>,
    /// Itag last played (for format continuity).
    pub last_video_itag: i32,
    /// Audio itag last played.
    pub last_audio_itag: i32,
    /// sabr-web-3: write the length prefixes the way the browser's
    /// encoder does ([`crate::proto::Writer::put_bytes_padded`]).
    pub browser_encoding: bool,
}

impl VideoPlaybackAbrRequest {
    /// Encodes the request body.
    pub fn to_bytes(&self) -> Vec<u8> {
        let browser = self.browser_encoding;
        let mut writer = proto::Writer::new();
        if let Some(state) = &self.client_abr_state {
            let mut child = proto::Writer::new();
            state.to_writer(&mut child);
            put_message_styled(&mut writer, field::ABR_CLIENT_STATE, &child, browser);
        }
        for format in &self.initialization_format_ids {
            put_format_styled(
                &mut writer,
                field::ABR_INITIALIZATION_FORMAT_IDS,
                format,
                browser,
            );
        }
        for range in &self.buffered_ranges {
            let mut child = proto::Writer::new();
            range.to_writer(&mut child, browser);
            put_message_styled(&mut writer, field::ABR_BUFFERED_RANGES, &child, browser);
        }
        if let Some(milliseconds) = self.media_start_time_ms {
            writer.put_int64(field::ABR_MEDIA_START_TIME_MS, milliseconds);
        }
        if !self.video_playback_ustreamer_config.is_empty() {
            writer.put_bytes(
                field::ABR_USTREAMER_CONFIG,
                &self.video_playback_ustreamer_config,
            );
        }
        for format in &self.selected_audio_format_ids {
            put_format_styled(
                &mut writer,
                field::ABR_SELECTED_AUDIO_FORMAT_IDS,
                format,
                browser,
            );
        }
        for format in &self.selected_video_format_ids {
            put_format_styled(
                &mut writer,
                field::ABR_SELECTED_VIDEO_FORMAT_IDS,
                format,
                browser,
            );
        }
        for format in &self.selected_caption_format_ids {
            put_format_styled(
                &mut writer,
                field::ABR_SELECTED_CAPTION_FORMAT_IDS,
                format,
                browser,
            );
        }
        if let Some(context) = &self.streamer_context {
            let child_bytes = context.to_bytes_styled(browser);
            if browser {
                writer.put_bytes_padded(
                    field::ABR_STREAMER_CONTEXT,
                    &child_bytes,
                    BROWSER_MESSAGE_WIDTH,
                );
            } else {
                writer.put_bytes(field::ABR_STREAMER_CONTEXT, &child_bytes);
            }
        }
        if self.last_video_itag != 0 {
            writer.put_int32(field::ABR_LAST_VIDEO_ITAG, self.last_video_itag);
        }
        if self.last_audio_itag != 0 {
            writer.put_int32(field::ABR_LAST_AUDIO_ITAG, self.last_audio_itag);
        }
        writer.into_bytes()
    }
}

/// `video_streaming.TimeRange`: a time span in container ticks. Media
/// headers for pushed segments carry their timing here (fields 11/12
/// are omitted); the timescale is per format (12800 for video, the
/// audio sample rate for audio — live capture 2026-12-01).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TimeRange {
    /// Range start in ticks.
    pub start_ticks: i64,
    /// Range length in ticks.
    pub duration_ticks: i64,
    /// Ticks per second.
    pub timescale: i64,
}

impl TimeRange {
    /// Decodes a `TimeRange` message.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut range = Self::default();
        read_fields(bytes, |number, value| {
            match number {
                1 => range.start_ticks = varint_to_i64(expect_varint(number, value)?),
                2 => range.duration_ticks = varint_to_i64(expect_varint(number, value)?),
                3 => range.timescale = varint_to_i64(expect_varint(number, value)?),
                _ => {}
            }
            Ok(())
        })?;
        Ok(range)
    }

    /// Start in milliseconds (rounded down, as YouTube's client does).
    pub fn start_ms(&self) -> i64 {
        if self.start_ticks <= 0 || self.timescale <= 0 {
            return 0;
        }
        crate::segment_index::ticks_to_ms(self.start_ticks as u64, self.timescale as u64, false)
    }

    /// Length in milliseconds (rounded up, as YouTube's client does).
    pub fn duration_ms(&self) -> i64 {
        if self.duration_ticks <= 0 || self.timescale <= 0 {
            return 0;
        }
        crate::segment_index::ticks_to_ms(self.duration_ticks as u64, self.timescale as u64, true)
    }
}

/// `misc.Range`: an inclusive byte range. Media-header field 6 and the
/// init/index ranges of `FormatInitializationMetadata` use it; live
/// traffic fills only the two legacy fields, the newer pair overrides
/// when present.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ByteRange {
    /// First byte, inclusive.
    pub start: i64,
    /// Last byte, inclusive.
    pub end: i64,
}

impl ByteRange {
    /// Decodes a `Range` message (fields 1/2 legacy, 3/4 current).
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut range = Self::default();
        read_fields(bytes, |number, value| {
            match number {
                1 | 3 => range.start = varint_to_i64(expect_varint(number, value)?),
                2 | 4 => range.end = varint_to_i64(expect_varint(number, value)?),
                _ => {}
            }
            Ok(())
        })?;
        Ok(range)
    }
}

/// One decoded `MEDIA_HEADER` part payload.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SabrMediaHeader {
    /// Id this segment's `MEDIA` parts are tagged with.
    pub header_id: u64,
    /// Video this segment belongs to.
    pub video_id: String,
    /// Format itag.
    pub itag: i32,
    /// Format last-modified time.
    pub last_modified: u64,
    /// Format xtags.
    pub xtags: String,
    /// Byte range this segment starts at, in the underlying file.
    pub start_byte_range: i64,
    /// Compression type (0 = none, 1 = gzip).
    pub compression_type: i32,
    /// Whether this describes an init segment.
    pub is_initialization_segment: bool,
    /// Segment sequence number.
    pub sequence_number: i32,
    /// Nominal bitrate (bits/s).
    pub bitrate_bps: i64,
    /// Segment media start time (ms).
    pub start_ms: i64,
    /// Segment duration (ms).
    pub duration_ms: i64,
    /// Full format key, when the header carries one (it does for pushed
    /// segments; live capture 2026-12-01).
    pub format_id: Option<FormatId>,
    /// Exact segment size in bytes (init headers: init plus index).
    pub segment_length_bytes: Option<i64>,
    /// Segment timing in container ticks. Pushed-segment headers omit
    /// fields 11/12, so this is the normal source of segment timing.
    pub time_range: Option<TimeRange>,
}

impl SabrMediaHeader {
    /// Decodes a `MEDIA_HEADER` payload.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut header = Self::default();
        read_fields(bytes, |number, value| {
            match number {
                field::HEADER_HEADER_ID => {
                    header.header_id = expect_varint(number, value)?;
                }
                field::HEADER_VIDEO_ID => {
                    header.video_id = lossy_string(expect_bytes(number, value)?);
                }
                field::HEADER_ITAG => {
                    header.itag = varint_to_i64(expect_varint(number, value)?) as i32;
                }
                field::HEADER_LAST_MODIFIED => {
                    header.last_modified = expect_varint(number, value)?;
                }
                field::HEADER_XTAGS => {
                    header.xtags = lossy_string(expect_bytes(number, value)?);
                }
                field::HEADER_START_BYTE_RANGE => {
                    header.start_byte_range = varint_to_i64(expect_varint(number, value)?);
                }
                field::HEADER_COMPRESSION_TYPE => {
                    header.compression_type = varint_to_i64(expect_varint(number, value)?) as i32;
                }
                field::HEADER_IS_INIT_SEGMENT => {
                    header.is_initialization_segment = expect_varint(number, value)? != 0;
                }
                field::HEADER_SEQUENCE_NUMBER => {
                    header.sequence_number = varint_to_i64(expect_varint(number, value)?) as i32;
                }
                field::HEADER_BITRATE_BPS => {
                    header.bitrate_bps = varint_to_i64(expect_varint(number, value)?);
                }
                field::HEADER_START_MS => {
                    header.start_ms = varint_to_i64(expect_varint(number, value)?);
                }
                field::HEADER_DURATION_MS => {
                    header.duration_ms = varint_to_i64(expect_varint(number, value)?);
                }
                field::HEADER_FORMAT_ID => {
                    header.format_id = Some(FormatId::from_bytes(expect_bytes(number, value)?)?);
                }
                field::HEADER_SEGMENT_LENGTH_BYTES => {
                    header.segment_length_bytes =
                        Some(varint_to_i64(expect_varint(number, value)?));
                }
                field::HEADER_TIME_RANGE => {
                    header.time_range = Some(TimeRange::from_bytes(expect_bytes(number, value)?)?);
                }
                _ => {}
            }
            Ok(())
        })?;
        Ok(header)
    }

    /// Segment start in ms: the stated value when positive, else the
    /// `timeRange` derivation (mirrors YouTube's `getStartMs`).
    pub fn resolved_start_ms(&self) -> i64 {
        if self.start_ms > 0 {
            self.start_ms
        } else {
            self.time_range.map_or(0, |range| range.start_ms())
        }
    }

    /// Segment duration in ms: the stated value when positive, else the
    /// `timeRange` derivation (mirrors YouTube's `getDurationMs`).
    pub fn resolved_duration_ms(&self) -> i64 {
        if self.duration_ms > 0 {
            self.duration_ms
        } else {
            self.time_range.map_or(0, |range| range.duration_ms())
        }
    }
}

/// One decoded `NEXT_REQUEST_POLICY` part payload. Its `Debug` names the
/// cookie's size, never its bytes.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct NextRequestPolicy {
    /// Server-imposed wait before the next request (ms; 0 = none).
    pub backoff_ms: i64,
    /// Opaque cookie to echo in the next request's
    /// [`StreamerContext::playback_cookie`].
    pub playback_cookie: Vec<u8>,
}

impl NextRequestPolicy {
    /// Decodes a `NEXT_REQUEST_POLICY` payload.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut policy = Self::default();
        read_fields(bytes, |number, value| {
            match number {
                field::POLICY_BACKOFF_MS => {
                    policy.backoff_ms = varint_to_i64(expect_varint(number, value)?);
                }
                field::POLICY_PLAYBACK_COOKIE => {
                    policy.playback_cookie = expect_bytes(number, value)?.to_vec();
                }
                _ => {}
            }
            Ok(())
        })?;
        Ok(policy)
    }
}

/// Decoded meaning of a `STREAM_PROTECTION_STATUS` status code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProtectionState {
    /// Media may continue.
    Ok,
    /// Attestation pending; media resumes when a token is provided.
    AttestationPending,
    /// Content is protected and this session has no valid token.
    Protected,
    /// Status code we have not seen documented.
    Unknown(i32),
}

impl fmt::Display for ProtectionState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ok => write!(f, "ok"),
            Self::AttestationPending => write!(f, "attestation pending"),
            Self::Protected => write!(f, "protected"),
            Self::Unknown(code) => write!(f, "unknown status {code}"),
        }
    }
}

/// One decoded `STREAM_PROTECTION_STATUS` part payload.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StreamProtectionStatus {
    /// Raw status code (1 ok, 2 attestation pending, 3 protected).
    pub status: i32,
    /// Maximum client retries the server will tolerate.
    pub max_retries: i32,
}

impl StreamProtectionStatus {
    /// Decodes a `STREAM_PROTECTION_STATUS` payload.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut status = Self::default();
        read_fields(bytes, |number, value| {
            match number {
                field::PROTECTION_STATUS => {
                    status.status = varint_to_i64(expect_varint(number, value)?) as i32;
                }
                field::PROTECTION_MAX_RETRIES => {
                    status.max_retries = varint_to_i64(expect_varint(number, value)?) as i32;
                }
                _ => {}
            }
            Ok(())
        })?;
        Ok(status)
    }

    /// The documented meaning of [`Self::status`].
    pub fn state(&self) -> ProtectionState {
        match self.status {
            1 => ProtectionState::Ok,
            2 => ProtectionState::AttestationPending,
            3 => ProtectionState::Protected,
            other => ProtectionState::Unknown(other),
        }
    }
}

/// One decoded `SABR_REDIRECT` part payload. Its `Debug` names the host
/// only: the URL's path and query are signed.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct SabrRedirect {
    /// The SABR base URL the session must continue against.
    pub url: String,
}

impl SabrRedirect {
    /// Decodes a `SABR_REDIRECT` payload.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut redirect = Self::default();
        read_fields(bytes, |number, value| {
            if number == field::REDIRECT_URL {
                redirect.url = lossy_string(expect_bytes(number, value)?);
            }
            Ok(())
        })?;
        Ok(redirect)
    }
}

/// `SabrContextUpdate.write_policy`: keep a stored context of the same
/// type instead of replacing it.
pub const CONTEXT_WRITE_POLICY_KEEP_EXISTING: i32 = 2;

/// One decoded `SABR_CONTEXT_UPDATE` part payload: an opaque context the
/// client stores by type and echoes in later requests'
/// [`StreamerContext::sabr_contexts`]. The desktop web client gets one
/// on its first response and no media until it is echoed (live
/// 2026-12-06).
#[derive(Clone, Default, PartialEq, Eq)]
pub struct SabrContextUpdate {
    /// Context type number.
    pub context_type: i32,
    /// Opaque context value (never logged).
    pub value: Vec<u8>,
    /// Send this context on every request from now on.
    pub send_by_default: bool,
    /// Write policy (0 unspecified, 1 overwrite, 2 keep existing).
    pub write_policy: i32,
}

impl std::fmt::Debug for SabrContextUpdate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SabrContextUpdate")
            .field("context_type", &self.context_type)
            .field("value_len", &self.value.len())
            .field("send_by_default", &self.send_by_default)
            .field("write_policy", &self.write_policy)
            .finish()
    }
}

impl SabrContextUpdate {
    /// Decodes a `SABR_CONTEXT_UPDATE` payload.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut update = Self::default();
        read_fields(bytes, |number, value| {
            match number {
                field::CONTEXT_UPDATE_TYPE => {
                    update.context_type = varint_to_i64(expect_varint(number, value)?) as i32;
                }
                field::CONTEXT_UPDATE_VALUE => {
                    update.value = expect_bytes(number, value)?.to_vec();
                }
                field::CONTEXT_UPDATE_SEND_BY_DEFAULT => {
                    update.send_by_default = expect_varint(number, value)? != 0;
                }
                field::CONTEXT_UPDATE_WRITE_POLICY => {
                    update.write_policy = varint_to_i64(expect_varint(number, value)?) as i32;
                }
                _ => {}
            }
            Ok(())
        })?;
        Ok(update)
    }
}

/// One decoded `SABR_CONTEXT_SENDING_POLICY` part payload: context types
/// to start sending, stop sending, or forget.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SabrContextSendingPolicy {
    /// Types to start sending.
    pub start: Vec<i32>,
    /// Types to stop sending (kept, reported as unsent).
    pub stop: Vec<i32>,
    /// Types to forget.
    pub discard: Vec<i32>,
}

impl SabrContextSendingPolicy {
    /// Decodes a `SABR_CONTEXT_SENDING_POLICY` payload; repeated fields
    /// may arrive packed or one varint per entry.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut policy = Self::default();
        read_fields(bytes, |number, value| {
            let list = match number {
                field::SENDING_POLICY_START => &mut policy.start,
                field::SENDING_POLICY_STOP => &mut policy.stop,
                field::SENDING_POLICY_DISCARD => &mut policy.discard,
                _ => return Ok(()),
            };
            match value {
                Value::LengthDelimited(packed) => list.extend(packed_varints(packed)?),
                other => list.push(varint_to_i64(expect_varint(number, other)?) as i32),
            }
            Ok(())
        })?;
        Ok(policy)
    }
}

/// The values of a packed repeated varint field.
fn packed_varints(packed: &[u8]) -> Result<Vec<i32>, ProtoError> {
    let mut values = Vec::new();
    let mut value: u64 = 0;
    let mut shift = 0u32;
    for &byte in packed {
        if shift >= 64 {
            return Err(ProtoError::VarintTooLong);
        }
        value |= u64::from(byte & 0x7F) << shift;
        if byte < 0x80 {
            values.push(varint_to_i64(value) as i32);
            value = 0;
            shift = 0;
        } else {
            shift += 7;
        }
    }
    if shift != 0 {
        return Err(ProtoError::Truncated);
    }
    Ok(values)
}

/// One decoded `SABR_ERROR` part payload (best effort: both fields are
/// server-defined strings/numbers and may be absent).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SabrError {
    /// Server-defined error type string.
    pub error_type: String,
    /// Server-defined error code.
    pub code: i32,
}

impl SabrError {
    /// Decodes a `SABR_ERROR` payload.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut error = Self::default();
        read_fields(bytes, |number, value| {
            match number {
                field::ERROR_TYPE => {
                    error.error_type = lossy_string(expect_bytes(number, value)?);
                }
                field::ERROR_CODE => {
                    error.code = varint_to_i64(expect_varint(number, value)?) as i32;
                }
                _ => {}
            }
            Ok(())
        })?;
        Ok(error)
    }
}

/// One decoded `FORMAT_INITIALIZATION_METADATA` part payload.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FormatInitializationMetadata {
    /// Video the format belongs to.
    pub video_id: String,
    /// The format this metadata describes.
    pub format: Option<FormatId>,
    /// Last media time covered (ms), when the server states an end.
    pub end_time_ms: Option<i64>,
    /// Last segment number covered, when the server states an end.
    pub end_segment_num: Option<i64>,
    /// Format mime type, e.g. `video/mp4`.
    pub mime_type: String,
    /// Byte range of the init segment inside the format's byte stream.
    pub init_segment_range: Option<ByteRange>,
    /// Byte range of the segment index (`sidx`/Cues) that follows.
    pub index_range: Option<ByteRange>,
    /// Last media time covered, in container ticks (with
    /// [`Self::end_time_timescale`]).
    pub end_time_ticks: Option<i64>,
    /// Timescale for [`Self::end_time_ticks`].
    pub end_time_timescale: Option<i64>,
}

impl FormatInitializationMetadata {
    /// Decodes a `FORMAT_INITIALIZATION_METADATA` payload.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut metadata = Self::default();
        read_fields(bytes, |number, value| {
            match number {
                field::FIM_VIDEO_ID => {
                    metadata.video_id = lossy_string(expect_bytes(number, value)?);
                }
                field::FIM_FORMAT => {
                    metadata.format = Some(FormatId::from_bytes(expect_bytes(number, value)?)?);
                }
                field::FIM_END_TIME_MS => {
                    metadata.end_time_ms = Some(varint_to_i64(expect_varint(number, value)?));
                }
                field::FIM_END_SEGMENT_NUM => {
                    metadata.end_segment_num = Some(varint_to_i64(expect_varint(number, value)?));
                }
                field::FIM_MIME_TYPE => {
                    metadata.mime_type = lossy_string(expect_bytes(number, value)?);
                }
                field::FIM_INIT_SEGMENT_RANGE => {
                    metadata.init_segment_range =
                        Some(ByteRange::from_bytes(expect_bytes(number, value)?)?);
                }
                field::FIM_INDEX_RANGE => {
                    metadata.index_range =
                        Some(ByteRange::from_bytes(expect_bytes(number, value)?)?);
                }
                field::FIM_END_TIME_TICKS => {
                    metadata.end_time_ticks = Some(varint_to_i64(expect_varint(number, value)?));
                }
                field::FIM_END_TIME_TIMESCALE => {
                    metadata.end_time_timescale =
                        Some(varint_to_i64(expect_varint(number, value)?));
                }
                _ => {}
            }
            Ok(())
        })?;
        Ok(metadata)
    }
}

/// A UMP part decoded according to its type. Control parts we parse give
/// typed payloads; the rest keep their raw bytes for the session driver.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DecodedPart {
    /// A segment start marker.
    MediaHeader(SabrMediaHeader),
    /// Media bytes for the segment of `header_id`.
    Media {
        /// The 1-byte segment header id prefixing the payload.
        header_id: u8,
        /// The media bytes themselves (a view of the part payload).
        bytes: Bytes,
    },
    /// The end marker of the current segment.
    MediaEnd,
    /// Format init metadata.
    FormatInitializationMetadata(FormatInitializationMetadata),
    /// Next-request backoff and playback cookie.
    NextRequestPolicy(NextRequestPolicy),
    /// Bot-protection status.
    StreamProtectionStatus(StreamProtectionStatus),
    /// Session must continue against another host.
    SabrRedirect(SabrRedirect),
    /// Server error for this request.
    SabrError(SabrError),
    /// The player response must be refetched.
    ReloadPlayerResponse,
    /// A context to store and echo in later requests.
    SabrContextUpdate(SabrContextUpdate),
    /// Which stored contexts to send.
    SabrContextSendingPolicy(SabrContextSendingPolicy),
    /// Any other part type, passed through unchanged.
    Unknown {
        /// Raw UMP part type.
        part_type: u32,
        /// Raw payload.
        payload: Bytes,
    },
}

/// Decodes one UMP payload by its part type. Only the wire layer is
/// applied; session rules (redirect limits, backoff caps) are the
/// session driver's job. Media and unknown parts keep views of `payload`
/// instead of copies.
pub fn classify(part_type: u32, payload: &Bytes) -> Result<DecodedPart, ProtoError> {
    use crate::ump::part_type;
    match part_type {
        part_type::MEDIA_HEADER => Ok(DecodedPart::MediaHeader(SabrMediaHeader::from_bytes(
            payload,
        )?)),
        part_type::MEDIA => {
            let Some(&header_id) = payload.first() else {
                return Err(ProtoError::Truncated);
            };
            Ok(DecodedPart::Media {
                header_id,
                bytes: payload.slice(1..),
            })
        }
        part_type::MEDIA_END => Ok(DecodedPart::MediaEnd),
        part_type::FORMAT_INITIALIZATION_METADATA => Ok(DecodedPart::FormatInitializationMetadata(
            FormatInitializationMetadata::from_bytes(payload)?,
        )),
        part_type::NEXT_REQUEST_POLICY => Ok(DecodedPart::NextRequestPolicy(
            NextRequestPolicy::from_bytes(payload)?,
        )),
        part_type::STREAM_PROTECTION_STATUS => Ok(DecodedPart::StreamProtectionStatus(
            StreamProtectionStatus::from_bytes(payload)?,
        )),
        part_type::SABR_REDIRECT => Ok(DecodedPart::SabrRedirect(SabrRedirect::from_bytes(
            payload,
        )?)),
        part_type::SABR_ERROR => Ok(DecodedPart::SabrError(SabrError::from_bytes(payload)?)),
        part_type::RELOAD_PLAYER_RESPONSE => Ok(DecodedPart::ReloadPlayerResponse),
        part_type::SABR_CONTEXT_UPDATE => Ok(DecodedPart::SabrContextUpdate(
            SabrContextUpdate::from_bytes(payload)?,
        )),
        part_type::SABR_CONTEXT_SENDING_POLICY => Ok(DecodedPart::SabrContextSendingPolicy(
            SabrContextSendingPolicy::from_bytes(payload)?,
        )),
        other => Ok(DecodedPart::Unknown {
            part_type: other,
            payload: payload.clone(),
        }),
    }
}

impl std::fmt::Debug for StreamerContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StreamerContext")
            .field("client_info", &self.client_info)
            .field("po_token_len", &self.po_token.len())
            .field("playback_cookie_len", &self.playback_cookie.len())
            .field("sabr_contexts", &self.sabr_contexts.len())
            .field("unsent_sabr_context_types", &self.unsent_sabr_context_types)
            .finish()
    }
}

impl std::fmt::Debug for NextRequestPolicy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NextRequestPolicy")
            .field("backoff_ms", &self.backoff_ms)
            .field("playback_cookie_len", &self.playback_cookie.len())
            .finish()
    }
}

impl std::fmt::Debug for SabrRedirect {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let host = reqwest::Url::parse(&self.url)
            .ok()
            .and_then(|parsed| parsed.host_str().map(str::to_owned));
        f.debug_struct("SabrRedirect").field("host", &host).finish()
    }
}

#[cfg(test)]
#[path = "messages_tests.rs"]
mod messages_tests;
