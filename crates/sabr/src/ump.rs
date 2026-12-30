//! UMP ("Universal Media Protocol") framing, the byte stream YouTube
//! serves for SABR (`Accept: application/vnd.yt-ump`).
//!
//! A stream is a flat sequence of parts:
//! `[type: compact-int][payload size: compact-int][payload bytes]`.
//! The compact integer is **not** a protobuf varint; see
//! [`read_compact_int`] for the exact encoding.

use std::error::Error;
use std::fmt;

use bytes::{Bytes, BytesMut};

/// Largest part payload we accept, in bytes. A single 4K media part has
/// been observed well under this; anything bigger is treated as hostile
/// or corrupt input and rejected before the payload is allocated.
pub const MAX_PART_PAYLOAD_BYTES: u64 = 64 * 1024 * 1024;

/// Largest value [`read_compact_int`] represents: the widest (5-byte)
/// compact int encodes `1 + u32::MAX`. Values above this cannot be
/// encoded and are rejected on both read and write.
pub const MAX_COMPACT_INT_VALUE: u64 = 1 + u32::MAX as u64;

/// Longest possible part header: two compact ints of 5 bytes each.
const MAX_HEADER_BYTES: usize = 10;

/// UMP part type numbers (from `ump_part_id` in YouTube's own generated
/// `googlevideo` protobuf package; identical values in PipePipe's
/// `UmpReader`). Unknown numbers are passed through untouched.
pub mod part_type {
    /// Live-stream metadata (head sequence number, DVR window).
    pub const LIVE_METADATA: u32 = 31;
    /// Backoff deadline and playback continuity cookie for the next POST.
    pub const NEXT_REQUEST_POLICY: u32 = 35;
    /// Per-format init-segment metadata (mime type, init range, end).
    pub const FORMAT_INITIALIZATION_METADATA: u32 = 42;
    /// The session must continue against a different SABR host.
    pub const SABR_REDIRECT: u32 = 43;
    /// Server-side error for the current request.
    pub const SABR_ERROR: u32 = 44;
    /// The player response must be refetched before continuing.
    pub const RELOAD_PLAYER_RESPONSE: u32 = 46;
    /// Updated SABR context the client must echo back.
    pub const SABR_CONTEXT_UPDATE: u32 = 57;
    /// Bot-protection state (ok / attestation pending / protected).
    pub const STREAM_PROTECTION_STATUS: u32 = 58;
    /// Which stored SABR contexts to start / stop sending, or discard.
    pub const SABR_CONTEXT_SENDING_POLICY: u32 = 59;
    /// Start of one media segment: carries a `SabrMediaHeader` payload.
    pub const MEDIA_HEADER: u32 = 20;
    /// Media bytes for the segment of the most recent `MEDIA_HEADER`;
    /// the payload starts with the 1-byte header id, then the bytes.
    pub const MEDIA: u32 = 21;
    /// End marker for the segment of the most recent `MEDIA_HEADER`.
    pub const MEDIA_END: u32 = 22;
}

/// Why a UMP byte stream could not be parsed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UmpError {
    /// The stream ended in the middle of a part header or payload.
    Truncated,
    /// A compact int encoded a value above [`MAX_COMPACT_INT_VALUE`]
    /// (or a part type above `u32::MAX`).
    CompactIntTooLarge,
    /// A part declared a payload above `limit` bytes.
    PayloadTooLarge {
        /// Part type whose header was rejected.
        part_type: u32,
        /// Size the header declared.
        size: u64,
        /// The active limit.
        limit: u64,
    },
    /// Buffered (incomplete) bytes exceeded the reader's internal buffer
    /// bound; the stream never produced a complete part.
    BufferLimitExceeded,
}

impl fmt::Display for UmpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Truncated => write!(f, "truncated UMP part"),
            Self::CompactIntTooLarge => write!(f, "compact int above the supported maximum"),
            Self::PayloadTooLarge {
                part_type,
                size,
                limit,
            } => write!(
                f,
                "UMP part {part_type} declares {size} bytes, above the limit of {limit}"
            ),
            Self::BufferLimitExceeded => write!(f, "UMP reader buffer limit exceeded"),
        }
    }
}

impl Error for UmpError {}

/// Parses one compact int at the start of `bytes`, returning its value and
/// the number of bytes consumed. [`UmpError::Truncated`] means more bytes
/// are needed; it does not mean the stream is corrupt.
///
/// The encoding (from PipePipe's `UmpReader`, confirmed against the
/// `googlevideo` client):
/// - first byte `< 128`: the value itself (1 byte).
/// - first byte `< 192`: `(b & 0x3F)` plus 64 × one following byte.
/// - first byte `< 224`: `(b & 0x1F)` plus 32 × two little-endian bytes.
/// - first byte `< 240`: `(b & 0x0F)` plus 16 × three little-endian bytes.
/// - otherwise: `1` plus four little-endian bytes.
pub fn read_compact_int(bytes: &[u8]) -> Result<(u64, usize), UmpError> {
    let Some(&first) = bytes.first() else {
        return Err(UmpError::Truncated);
    };
    let (width, base, scale): (usize, u64, u64) = if first < 128 {
        (1, u64::from(first), 0)
    } else if first < 192 {
        (2, u64::from(first & 0x3F), 64)
    } else if first < 224 {
        (3, u64::from(first & 0x1F), 32)
    } else if first < 240 {
        (4, u64::from(first & 0x0F), 16)
    } else {
        (5, 1, 1)
    };
    if bytes.len() < width {
        return Err(UmpError::Truncated);
    }
    let tail = &bytes[1..width];
    let extra: u64 = if width == 1 {
        0
    } else if width == 2 {
        u64::from(tail[0])
    } else if width == 5 {
        // The 5-byte form ignores the low nibble of the first byte.
        u64::from(u32::from_le_bytes([tail[0], tail[1], tail[2], tail[3]]))
    } else {
        let mut le = [0u8; 4];
        le[..tail.len()].copy_from_slice(tail);
        // 2/3/4-byte forms are little-endian in the tail; the 3rd form's
        // "64 ×" case was width 2, handled above.
        u64::from(u32::from_le_bytes(le))
    };
    let value = if width == 5 {
        1 + extra
    } else {
        base + scale * extra
    };
    if value > MAX_COMPACT_INT_VALUE {
        return Err(UmpError::CompactIntTooLarge);
    }
    Ok((value, width))
}

/// Appends `value` in the smallest compact-int form that holds it.
/// [`UmpError::CompactIntTooLarge`] if above [`MAX_COMPACT_INT_VALUE`].
pub fn write_compact_int(value: u64, out: &mut Vec<u8>) -> Result<(), UmpError> {
    if value > MAX_COMPACT_INT_VALUE {
        return Err(UmpError::CompactIntTooLarge);
    }
    if value < 128 {
        out.push(value as u8);
    } else if value < 16_384 {
        out.push(128 | (value % 64) as u8);
        out.push((value / 64) as u8);
    } else if value < 2_097_152 {
        out.push(192 | (value % 32) as u8);
        out.extend_from_slice(&((value / 32) as u16).to_le_bytes());
    } else if value < 268_435_456 {
        out.push(224 | (value % 16) as u8);
        out.extend_from_slice(&((value / 16) as u32).to_le_bytes()[..3]);
    } else {
        out.push(240);
        out.extend_from_slice(&((value - 1) as u32).to_le_bytes());
    }
    Ok(())
}

/// One parsed UMP part. Unknown part types pass through with their raw
/// number; classifying them is the caller's job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    /// Raw UMP part type number (see [`part_type`] for the known ones).
    pub part_type: u32,
    /// Payload bytes: a shared view of the reader's buffer (no copy).
    pub payload: Bytes,
}

/// Incremental UMP part reader. Feed arbitrary byte chunks with
/// [`UmpReader::feed`], then drain complete parts with
/// [`UmpReader::next_part`], and call [`UmpReader::finish`] at end of
/// stream to catch a truncated trailing part.
///
/// A payload larger than the configured limit is rejected when its header
/// is parsed, before its bytes are buffered or allocated.
#[derive(Debug)]
pub struct UmpReader {
    buf: BytesMut,
    limit: u64,
}

impl Default for UmpReader {
    fn default() -> Self {
        Self::new()
    }
}

impl UmpReader {
    /// Reader with the default payload limit
    /// ([`MAX_PART_PAYLOAD_BYTES`]).
    pub fn new() -> Self {
        Self::with_limit(MAX_PART_PAYLOAD_BYTES)
    }

    /// Reader with a custom per-part payload limit, in bytes.
    pub fn with_limit(limit: u64) -> Self {
        Self {
            buf: BytesMut::new(),
            limit,
        }
    }

    /// Buffered bytes not yet forming a complete part.
    pub fn len(&self) -> usize {
        self.buf.len()
    }

    /// Whether no partial part is buffered.
    pub fn is_empty(&self) -> bool {
        self.buf.is_empty()
    }

    /// Appends a chunk received from the network.
    ///
    /// The buffer can only hold one incomplete part plus its header, so
    /// growth past `limit + MAX_HEADER_BYTES` means the stream is broken
    /// (this also bounds memory when a peer never finishes a part).
    pub fn feed(&mut self, bytes: &[u8]) -> Result<(), UmpError> {
        self.buf.extend_from_slice(bytes);
        let bound = self
            .limit
            .saturating_add(MAX_HEADER_BYTES as u64)
            .min(usize::MAX as u64) as usize;
        if self.buf.len() > bound {
            return Err(UmpError::BufferLimitExceeded);
        }
        Ok(())
    }

    /// Returns the next complete part, or `None` if more bytes are needed.
    /// A malformed or oversized part header is an error.
    pub fn next_part(&mut self) -> Result<Option<Part>, UmpError> {
        if self.buf.is_empty() {
            return Ok(None);
        }
        let (part_type, type_len) = match read_compact_int(&self.buf) {
            Ok(parsed) => parsed,
            Err(UmpError::Truncated) => return Ok(None),
            Err(err) => return Err(err),
        };
        if part_type > u32::MAX as u64 {
            return Err(UmpError::CompactIntTooLarge);
        }
        let (size, size_len) = match read_compact_int(&self.buf[type_len..]) {
            Ok(parsed) => parsed,
            Err(UmpError::Truncated) => return Ok(None),
            Err(err) => return Err(err),
        };
        let part_type = part_type as u32;
        if size > self.limit {
            return Err(UmpError::PayloadTooLarge {
                part_type,
                size,
                limit: self.limit,
            });
        }
        let size = size as usize;
        let header_len = type_len + size_len;
        if self.buf.len() - header_len < size {
            return Ok(None);
        }
        // Split the part off the front instead of draining it: no copy of
        // the payload and no shift of the bytes behind it.
        let mut frame = self.buf.split_to(header_len + size);
        let payload = frame.split_off(header_len).freeze();
        Ok(Some(Part { part_type, payload }))
    }

    /// Signals end of stream: [`Ok`] only when no partial part is
    /// buffered; a leftover header or short payload is
    /// [`UmpError::Truncated`].
    pub fn finish(&mut self) -> Result<(), UmpError> {
        if self.buf.is_empty() {
            Ok(())
        } else {
            self.buf.clear();
            Err(UmpError::Truncated)
        }
    }
}

#[cfg(test)]
#[path = "ump_tests.rs"]
mod ump_tests;
