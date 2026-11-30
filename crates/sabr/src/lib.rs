//! Pure wire layer for YouTube's SABR (Server-Abr) adaptive streaming
//! protocol: UMP part framing ([`ump`]), a minimal protobuf wire codec
//! ([`proto`]) and the request/response message layouts ([`messages`]).
//!
//! No I/O, no network, no routes: this crate only turns bytes into typed
//! parts/messages and back. The session driver (yt-sabr-2) will layer
//! async HTTP on top.
//!
//! Protocol reference: the layouts and framing were re-derived from the
//! research in `docs/research/yt-auth-sabr.md` §2, cross-checked against
//! PipePipe / PipePipeExtractor (InfinityLoop1308, GPL-3.0) as the protocol
//! reference, and verified against YouTube's own generated protobuf classes
//! (`googlevideo` npm package 5.0.1). No code was copied; see
//! `crates/sabr/NOTICE` and `docs/inventory/sabr-wire.md`.

#![forbid(unsafe_code)]

pub mod messages;
pub mod proto;
pub mod ump;

pub use messages::{
    BufferedRange, ClientAbrState, ClientInfo, DecodedPart, FormatId, FormatInitializationMetadata,
    NextRequestPolicy, ProtectionState, SabrContext, SabrError, SabrMediaHeader, SabrRedirect,
    StreamProtectionStatus, StreamerContext, VISIBILITY_VISIBLE, VideoPlaybackAbrRequest, classify,
};
pub use proto::{ProtoError, Reader, Value, WireType, Writer};
pub use ump::{
    MAX_COMPACT_INT_VALUE, MAX_PART_PAYLOAD_BYTES, Part, UmpError, UmpReader, part_type,
    read_compact_int, write_compact_int,
};
