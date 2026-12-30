//! Minimal protobuf wire-format codec: enough varint / fixed /
//! length-delimited support to build SABR requests and parse SABR
//! responses by hand (the precedent in this tree is the hand-built
//! continuation-token protobuf in the rustypipe fork, `RENARD-CHANGES.md` patch 1).
//!
//! The [`Reader`] tolerates unknown fields (it yields them; skipping is
//! implicit) and rejects truncated or overlong input with [`ProtoError`].
//! Groups (wire types 3/4) are not part of proto3 and are rejected.

use std::error::Error;
use std::fmt;

/// Maximum nesting depth a [`Reader`] child created by [`Reader::enter`]
/// may reach; guards against self-nesting hostile messages.
pub const MAX_NESTING_DEPTH: usize = 8;

/// Maximum size, in bytes, of any one length-delimited field the
/// [`Reader`] will hand out. Larger declared lengths are rejected before
/// any slice beyond the input itself is produced.
pub const MAX_LENGTH_DELIMITED_BYTES: usize = 8 * 1024 * 1024;

/// Longest accepted varint (protobuf allows at most 10 bytes for 64 bits).
const MAX_VARINT_BYTES: usize = 10;

/// Protobuf wire types we support.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WireType {
    /// Variable-length integer.
    Varint,
    /// 8 fixed bytes (fixed64 / sfixed64 / double).
    Fixed64,
    /// Length-delimited (bytes / string / embedded message).
    LengthDelimited,
    /// 4 fixed bytes (fixed32 / sfixed32 / float).
    Fixed32,
}

impl WireType {
    fn from_tag_bits(bits: u8) -> Result<Self, ProtoError> {
        match bits {
            0 => Ok(Self::Varint),
            1 => Ok(Self::Fixed64),
            2 => Ok(Self::LengthDelimited),
            5 => Ok(Self::Fixed32),
            other => Err(ProtoError::UnsupportedWireType(other)),
        }
    }
}

/// One decoded field value borrowed from the input.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Value<'a> {
    /// Wire type 0.
    Varint(u64),
    /// Wire type 1.
    Fixed64(u64),
    /// Wire type 2.
    LengthDelimited(&'a [u8]),
    /// Wire type 5.
    Fixed32(u32),
}

impl Value<'_> {
    /// The wire type this value arrived on.
    pub fn wire_type(&self) -> WireType {
        match self {
            Self::Varint(_) => WireType::Varint,
            Self::Fixed64(_) => WireType::Fixed64,
            Self::LengthDelimited(_) => WireType::LengthDelimited,
            Self::Fixed32(_) => WireType::Fixed32,
        }
    }
}

/// Why a protobuf message could not be parsed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProtoError {
    /// Input ended mid-tag, mid-varint or mid-length-delimited value.
    Truncated,
    /// A varint used more than [`MAX_VARINT_BYTES`] bytes.
    VarintTooLong,
    /// Tag decoded to field number 0 or above `1 << 29` (invalid).
    InvalidFieldNumber(u32),
    /// Wire type 3 or 4 (message-set groups), which we do not support.
    UnsupportedWireType(u8),
    /// A length-delimited field declared more bytes than were left in the
    /// input, or more than [`MAX_LENGTH_DELIMITED_BYTES`].
    LengthLimitExceeded,
    /// [`Reader::enter`] nested deeper than [`MAX_NESTING_DEPTH`].
    DepthLimitExceeded,
    /// A known field arrived on the wrong wire type.
    UnexpectedWireType {
        /// Field number that carried the wrong wire type.
        field: u32,
        /// The wire type it arrived on.
        actual: WireType,
    },
}

impl fmt::Display for ProtoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Truncated => write!(f, "truncated protobuf message"),
            Self::VarintTooLong => write!(f, "varint longer than {MAX_VARINT_BYTES} bytes"),
            Self::InvalidFieldNumber(field) => write!(f, "invalid protobuf field number {field}"),
            Self::UnsupportedWireType(bits) => write!(f, "unsupported wire type {bits}"),
            Self::LengthLimitExceeded => write!(f, "length-delimited field too large"),
            Self::DepthLimitExceeded => write!(f, "protobuf nesting above the depth limit"),
            Self::UnexpectedWireType { field, actual } => {
                write!(f, "field {field} arrived on wire type {actual:?}")
            }
        }
    }
}

impl Error for ProtoError {}

/// Growable protobuf message writer. Every `put_*` writes
/// `tag + value` for one field; nothing is validated against a schema.
#[derive(Debug, Default, Clone)]
pub struct Writer {
    buf: Vec<u8>,
}

impl Writer {
    /// Empty writer.
    pub fn new() -> Self {
        Self { buf: Vec::new() }
    }

    /// The message bytes written so far.
    pub fn as_slice(&self) -> &[u8] {
        &self.buf
    }

    /// Consumes the writer, returning the message bytes.
    pub fn into_bytes(self) -> Vec<u8> {
        self.buf
    }

    fn put_tag(&mut self, field: u32, wire: u8) {
        Self::write_raw_varint(&mut self.buf, u64::from(field) << 3 | u64::from(wire));
    }

    fn write_raw_varint(out: &mut Vec<u8>, mut value: u64) {
        loop {
            let byte = (value & 0x7F) as u8;
            value >>= 7;
            if value == 0 {
                out.push(byte);
                return;
            }
            out.push(byte | 0x80);
        }
    }

    /// Field on wire type 0.
    pub fn put_varint(&mut self, field: u32, value: u64) {
        self.put_tag(field, 0);
        Self::write_raw_varint(&mut self.buf, value);
    }

    /// `bool` field (varint 0/1).
    pub fn put_bool(&mut self, field: u32, value: bool) {
        self.put_varint(field, u64::from(value));
    }

    /// `int32` field; negative values take the 10-byte form.
    pub fn put_int32(&mut self, field: u32, value: i32) {
        self.put_varint(field, value as u32 as u64);
    }

    /// `int64` field; negative values take the 10-byte form.
    pub fn put_int64(&mut self, field: u32, value: i64) {
        self.put_varint(field, value as u64);
    }

    /// `float` field on wire type 5.
    pub fn put_float(&mut self, field: u32, value: f32) {
        self.put_tag(field, 5);
        self.buf.extend_from_slice(&value.to_le_bytes());
    }

    /// Raw 32-bit fixed field on wire type 5.
    pub fn put_fixed32(&mut self, field: u32, value: u32) {
        self.put_tag(field, 5);
        self.buf.extend_from_slice(&value.to_le_bytes());
    }

    /// Raw 64-bit fixed field on wire type 1.
    pub fn put_fixed64(&mut self, field: u32, value: u64) {
        self.put_tag(field, 1);
        self.buf.extend_from_slice(&value.to_le_bytes());
    }

    /// `bytes` field (wire type 2).
    pub fn put_bytes(&mut self, field: u32, value: &[u8]) {
        self.put_tag(field, 2);
        Self::write_raw_varint(&mut self.buf, value.len() as u64);
        self.buf.extend_from_slice(value);
    }

    /// `string` field (wire type 2).
    pub fn put_string(&mut self, field: u32, value: &str) {
        self.put_bytes(field, value.as_bytes());
    }

    /// Nested message field: the child writer's bytes are embedded with a
    /// length prefix.
    pub fn put_message(&mut self, field: u32, child: &Writer) {
        self.put_bytes(field, child.as_slice());
    }

    /// `bytes` field whose length prefix takes `width` bytes: a padded
    /// (non-minimal) varint, the way the browser's encoder writes some
    /// lengths (sabr-web-3). A length too large for `width` takes the
    /// bytes it needs. Decoders read it like any varint.
    pub fn put_bytes_padded(&mut self, field: u32, value: &[u8], width: usize) {
        self.put_tag(field, 2);
        let mut length = value.len() as u64;
        let mut written = 0;
        loop {
            let byte = (length & 0x7F) as u8;
            length >>= 7;
            written += 1;
            if length == 0 && written >= width {
                self.buf.push(byte);
                break;
            }
            self.buf.push(byte | 0x80);
        }
        self.buf.extend_from_slice(value);
    }

    /// [`Writer::put_message`] with a padded length prefix
    /// ([`Writer::put_bytes_padded`]).
    pub fn put_message_padded(&mut self, field: u32, child: &Writer, width: usize) {
        self.put_bytes_padded(field, child.as_slice(), width);
    }
}

/// Iterator over the `(field number, value)` pairs of one encoded message.
/// Unknown fields are yielded, not rejected. Call [`Reader::next`]
/// directly; the iterator item is a `Result` so malformed input surfaces
/// an error instead of ending the message silently.
#[derive(Debug, Clone)]
pub struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
    depth: usize,
}

impl<'a> Reader<'a> {
    /// Reader over a top-level message.
    pub fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            pos: 0,
            depth: 0,
        }
    }

    /// Current nesting depth of this reader (0 for a top-level message).
    pub fn depth(&self) -> usize {
        self.depth
    }

    /// Child reader for a nested message field, or
    /// [`ProtoError::DepthLimitExceeded`] past [`MAX_NESTING_DEPTH`].
    pub fn enter(&self, nested: &'a [u8]) -> Result<Self, ProtoError> {
        if self.depth + 1 > MAX_NESTING_DEPTH {
            return Err(ProtoError::DepthLimitExceeded);
        }
        Ok(Self {
            data: nested,
            pos: 0,
            depth: self.depth + 1,
        })
    }

    fn read_raw_varint(&mut self) -> Result<u64, ProtoError> {
        let mut value: u64 = 0;
        for byte_index in 0..MAX_VARINT_BYTES {
            let byte = *self.data.get(self.pos).ok_or(ProtoError::Truncated)?;
            self.pos += 1;
            value |= u64::from(byte & 0x7F) << (7 * byte_index as u32);
            if byte < 0x80 {
                return Ok(value);
            }
        }
        // Ten bytes seen, none of them terminating: not a valid varint.
        Err(ProtoError::VarintTooLong)
    }

    /// Reads one field, or `None` at the exact end of the message.
    fn read_next(&mut self) -> Option<Result<(u32, Value<'a>), ProtoError>> {
        if self.pos >= self.data.len() {
            return None;
        }
        Some(self.read_field())
    }

    fn read_field(&mut self) -> Result<(u32, Value<'a>), ProtoError> {
        let tag = self.read_raw_varint()?;
        // Checked on the full 64-bit tag: a cast first would wrap a huge
        // field number into the valid range.
        let wide_field_number = tag >> 3;
        if wide_field_number == 0 || wide_field_number >= 1 << 29 {
            return Err(ProtoError::InvalidFieldNumber(
                u32::try_from(wide_field_number).unwrap_or(u32::MAX),
            ));
        }
        let field_number = wide_field_number as u32;
        let wire = WireType::from_tag_bits((tag & 0b111) as u8)?;
        let value = match wire {
            WireType::Varint => Value::Varint(self.read_raw_varint()?),
            WireType::Fixed64 => {
                let bytes = self.take(8)?;
                Value::Fixed64(u64::from_le_bytes([
                    bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
                ]))
            }
            WireType::Fixed32 => {
                let bytes = self.take(4)?;
                Value::Fixed32(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
            }
            WireType::LengthDelimited => {
                let declared = self.read_raw_varint()?;
                if declared > MAX_LENGTH_DELIMITED_BYTES as u64 {
                    return Err(ProtoError::LengthLimitExceeded);
                }
                Value::LengthDelimited(self.take(declared as usize)?)
            }
        };
        Ok((field_number, value))
    }

    fn take(&mut self, count: usize) -> Result<&'a [u8], ProtoError> {
        let end = self
            .pos
            .checked_add(count)
            .ok_or(ProtoError::LengthLimitExceeded)?;
        let slice = self.data.get(self.pos..end).ok_or(ProtoError::Truncated)?;
        self.pos = end;
        Ok(slice)
    }
}

impl<'a> Iterator for Reader<'a> {
    type Item = Result<(u32, Value<'a>), ProtoError>;

    fn next(&mut self) -> Option<Self::Item> {
        self.read_next()
    }
}

/// Checks a value is a varint or reports the wire-type mismatch.
pub fn expect_varint(field: u32, value: &Value<'_>) -> Result<u64, ProtoError> {
    match value {
        Value::Varint(v) => Ok(*v),
        other => Err(ProtoError::UnexpectedWireType {
            field,
            actual: other.wire_type(),
        }),
    }
}

/// Checks a value is length-delimited bytes or reports the mismatch.
pub fn expect_bytes<'v>(field: u32, value: &'v Value<'_>) -> Result<&'v [u8], ProtoError> {
    match value {
        Value::LengthDelimited(v) => Ok(v),
        other => Err(ProtoError::UnexpectedWireType {
            field,
            actual: other.wire_type(),
        }),
    }
}

/// Checks a value is a fixed32 or reports the wire-type mismatch.
pub fn expect_fixed32(field: u32, value: &Value<'_>) -> Result<u32, ProtoError> {
    match value {
        Value::Fixed32(v) => Ok(*v),
        other => Err(ProtoError::UnexpectedWireType {
            field,
            actual: other.wire_type(),
        }),
    }
}

/// Converts a varint to `i64` following protobuf two's-complement
/// int64 semantics (values written by [`Writer::put_int64`]).
pub fn varint_to_i64(value: u64) -> i64 {
    value as i64
}

#[cfg(test)]
#[path = "proto_tests.rs"]
mod proto_tests;
