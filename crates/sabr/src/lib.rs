//! Wire layer and session driver for YouTube's SABR (Server-Abr) adaptive
//! streaming protocol: UMP part framing ([`ump`]), a minimal protobuf wire
//! codec ([`proto`]), the request/response message layouts ([`messages`]),
//! the HTTP transport ([`transport`]) and the session driver ([`session`]).
//!
//! No routes and no UI: this crate turns bytes into typed parts/messages
//! and drives one playback session from a caller-supplied streaming URL.
//!
//! Protocol reference: the layouts and framing were re-derived from the
//! research in `docs/research/yt-auth-sabr.md` §2, cross-checked against
//! PipePipe / PipePipeExtractor (InfinityLoop1308, GPL-3.0) as the protocol
//! reference, and verified against YouTube's own generated protobuf classes
//! (`googlevideo` npm package 5.0.1). No code was copied; see
//! `crates/sabr/NOTICE` and `docs/inventory/sabr-wire.md`.

#![forbid(unsafe_code)]

pub mod browser_state;
pub mod messages;
pub mod po_token_refresh;
pub mod proto;
pub mod segment_index;
pub mod session;
pub mod stream;
pub mod transport;
pub mod ump;

pub use messages::{
    BufferedRange, ClientAbrState, ClientInfo, DecodedPart, FormatId, FormatInitializationMetadata,
    NextRequestPolicy, ProtectionState, SabrContext, SabrError, SabrMediaHeader, SabrRedirect,
    StreamProtectionStatus, StreamerContext, VISIBILITY_VISIBLE, VideoPlaybackAbrRequest, classify,
};
pub use po_token_refresh::PoTokenSource;
pub use proto::{ProtoError, Reader, Value, WireType, Writer};
pub use session::{
    DEFAULT_MAX_ASSEMBLING_BYTES, SabrClientIdentity, SabrError as SabrSessionError, SabrFormat,
    SabrInnertubeClient, SabrItem, SabrSegment, SabrSession, SabrStartInput, po_token_bytes,
};
pub use stream::{
    DEFAULT_FORWARD_DRIVE_LIMIT, DEFAULT_IDLE_TIMEOUT, DEFAULT_MAX_CACHED_BYTES,
    DEFAULT_MAX_GUEST_STREAMS, DEFAULT_MAX_SEGMENT_BYTES, DEFAULT_MAX_STREAMS_PER_USER,
    DEFAULT_MAX_STREAMS_TOTAL, DEFAULT_MIN_SEEK_DISTANCE, DEFAULT_REQUEST_WAIT, FormatDescription,
    FormatKey, SabrStream, SabrStreamKey, SabrStreamTable, SabrTableError, StreamError,
    StreamLimits, StreamReadiness, TableLimits, TimelineEntry,
};
pub use transport::{
    HttpSabrTransport, SabrQuery, SabrTransport, TransportResponse, is_googlevideo_url,
};
pub use ump::{
    MAX_COMPACT_INT_VALUE, MAX_PART_PAYLOAD_BYTES, Part, UmpError, UmpReader, part_type,
    read_compact_int, write_compact_int,
};

#[cfg(test)]
mod browser_layout_tests;

/// Locks `mutex`, going on with its data when a holder panicked: every
/// lock in this crate guards plain bookkeeping that stays usable, and a
/// stream must keep serving its other viewers (one place for the rule
/// the crate used in about twenty).
pub(crate) fn lock_or_recover<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}
