//! A pure parser for the ISO BMFF `sidx` (segment index) box, producing the
//! per-segment byte sizes and durations an HLS media playlist needs.
//!
//! The box is read in place from a byte buffer; no allocation beyond the
//! resulting segment list. Version 0 and version 1 boxes are both supported
//! (the layout YouTube and DASH-IF use).
//!
//! Segment offsets in the box are relative to the first byte after the
//! index range (`indexEnd + 1`), which the caller adds to `offset`.

use std::fmt;

/// A single failure to parse a `sidx` box.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    message: String,
}

impl ParseError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ParseError {}

/// One reference entry of a `sidx` box. `offset` is relative to the first
/// byte after the index range (`indexEnd + 1`), including the box's
/// `first_offset`; `size` is the segment's length in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SidxSegment {
    /// First byte of the segment, relative to `indexEnd + 1`.
    pub offset: u64,
    /// Number of bytes of the segment.
    pub size: u32,
    /// Segment duration in `timescale` units.
    pub duration: u32,
}

impl SidxSegment {
    /// The duration of the segment in seconds, for a box with `timescale`.
    pub fn duration_secs(&self, timescale: u32) -> f64 {
        self.duration as f64 / timescale as f64
    }
}

/// A parsed `sidx` box.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sidx {
    /// The `timescale` of the box; `duration / timescale` is seconds.
    pub timescale: u32,
    /// The `first_offset` of the box (0 when the box starts at file start).
    pub first_offset: u64,
    /// The reference entries, in box order.
    pub segments: Vec<SidxSegment>,
}

/// The four-character type of the `sidx` box.
const SIDX_TYPE: &[u8; 4] = b"sidx";

/// Parses a `sidx` box from `data`, which must start at the box header.
pub fn parse(data: &[u8]) -> Result<Sidx, ParseError> {
    let mut c = Cursor::new(data);
    c.u32()?; // box size, not needed: we read exactly the fields we need
    let box_type = c.box_type()?;
    if box_type != *SIDX_TYPE {
        return Err(ParseError::new("not a sidx box"));
    }
    let version = (c.u32()? >> 24) as u8; // full box: version + flags
    c.u32()?; // reference_ID (present in both versions)
    let timescale = c.u32()?;
    if timescale == 0 {
        return Err(ParseError::new("sidx timescale is zero"));
    }
    // earliest_presentation_time (not needed for the playlist)
    if version >= 1 {
        c.u64()?;
    } else {
        c.u32()?;
    }
    let first_offset = if version >= 1 {
        c.u64()?
    } else {
        c.u32()? as u64
    };
    c.u16()?; // reserved
    let entry_count = c.u16()? as usize;
    let mut segments = Vec::with_capacity(entry_count);
    let mut offset = first_offset;
    for _ in 0..entry_count {
        let reference = c.u32()?;
        // Bit 31 is the reference type; the low 31 bits are the segment's
        // length in bytes (the referenced_size).
        let size = reference & 0x7FFF_FFFF;
        let duration = c.u32()?; // subsegment_duration
        c.u32()?; // SAP info: starts_with_SAP + SAP_type + SAP_delta_time
        segments.push(SidxSegment {
            offset,
            size,
            duration,
        });
        offset = offset.saturating_add(size as u64);
    }
    Ok(Sidx {
        timescale,
        first_offset,
        segments,
    })
}

/// A little big-endian cursor over a byte buffer.
struct Cursor<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn need(&self, n: usize) -> Result<(), ParseError> {
        if self.pos + n <= self.data.len() {
            Ok(())
        } else {
            Err(ParseError::new("truncated sidx"))
        }
    }

    fn u16(&mut self) -> Result<u16, ParseError> {
        let mut b = [0u8; 2];
        self.need(2)?;
        b.copy_from_slice(&self.data[self.pos..self.pos + 2]);
        self.pos += 2;
        Ok(u16::from_be_bytes(b))
    }

    fn u32(&mut self) -> Result<u32, ParseError> {
        let mut b = [0u8; 4];
        self.need(4)?;
        b.copy_from_slice(&self.data[self.pos..self.pos + 4]);
        self.pos += 4;
        Ok(u32::from_be_bytes(b))
    }

    fn u64(&mut self) -> Result<u64, ParseError> {
        let mut b = [0u8; 8];
        self.need(8)?;
        b.copy_from_slice(&self.data[self.pos..self.pos + 8]);
        self.pos += 8;
        Ok(u64::from_be_bytes(b))
    }

    fn box_type(&mut self) -> Result<[u8; 4], ParseError> {
        self.need(4)?;
        let mut t = [0u8; 4];
        t.copy_from_slice(&self.data[self.pos..self.pos + 4]);
        self.pos += 4;
        Ok(t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds a version 0 box with the given `first_offset`; each entry is
    /// `(duration, size)` and offsets accumulate from the first entry.
    fn build_v0(entries: &[(u32, u32)], first_offset: u32, timescale: u32) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(&0u32.to_be_bytes());
        v.extend_from_slice(b"sidx");
        v.extend_from_slice(&0u32.to_be_bytes()); // version 0, flags 0
        v.extend_from_slice(&0u32.to_be_bytes()); // reference_ID
        v.extend_from_slice(&timescale.to_be_bytes());
        v.extend_from_slice(&0u32.to_be_bytes()); // earliest_presentation_time
        v.extend_from_slice(&first_offset.to_be_bytes());
        push_entries(&mut v, entries);
        let size = v.len() as u32;
        v[0..4].copy_from_slice(&size.to_be_bytes());
        v
    }

    /// Builds a version 1 box with 8-byte `earliest_presentation_time` and
    /// `first_offset`; each entry is `(duration, size)`.
    fn build_v1(entries: &[(u32, u32)], first_offset: u64, timescale: u32) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(&0u32.to_be_bytes());
        v.extend_from_slice(b"sidx");
        v.extend_from_slice(&[1, 0, 0, 0]); // version 1, flags 0
        v.extend_from_slice(&0u32.to_be_bytes()); // reference_ID
        v.extend_from_slice(&timescale.to_be_bytes());
        v.extend_from_slice(&0u64.to_be_bytes()); // earliest_presentation_time
        v.extend_from_slice(&first_offset.to_be_bytes());
        push_entries(&mut v, entries);
        let size = v.len() as u32;
        v[0..4].copy_from_slice(&size.to_be_bytes());
        v
    }

    /// The `reserved`/`entry_count` pair and the 12-byte reference entries:
    /// `(reference_type 0 | referenced_size)`, `subsegment_duration`, SAP info.
    fn push_entries(v: &mut Vec<u8>, entries: &[(u32, u32)]) {
        v.extend_from_slice(&0u16.to_be_bytes()); // reserved
        v.extend_from_slice(&(entries.len() as u16).to_be_bytes());
        for (duration, size) in entries {
            v.extend_from_slice(&(*size).to_be_bytes());
            v.extend_from_slice(&duration.to_be_bytes());
            v.extend_from_slice(&0u32.to_be_bytes()); // SAP info
        }
    }

    #[test]
    fn parses_v0_offsets_sizes_and_durations() {
        let data = build_v0(&[(5000, 1000), (2500, 500)], 0, 1000);
        let sidx = parse(&data).expect("parses");
        assert_eq!(sidx.timescale, 1000);
        assert_eq!(sidx.first_offset, 0);
        assert_eq!(sidx.segments.len(), 2);

        let first = sidx.segments[0];
        assert_eq!(first.offset, 0);
        assert_eq!(first.size, 1000);
        assert_eq!(first.duration_secs(1000), 5.0);

        let second = sidx.segments[1];
        assert_eq!(second.offset, 1000);
        assert_eq!(second.size, 500);
        assert_eq!(second.duration_secs(1000), 2.5);
    }

    #[test]
    fn parses_v1_first_offset_added_to_offsets() {
        let data = build_v1(&[(1000, 1000), (1000, 2000)], 100, 1000);
        let sidx = parse(&data).expect("parses");
        assert_eq!(sidx.timescale, 1000);
        assert_eq!(sidx.first_offset, 100);
        assert_eq!(sidx.segments.len(), 2);
        assert_eq!(sidx.segments[0].offset, 100);
        assert_eq!(sidx.segments[0].size, 1000);
        assert_eq!(sidx.segments[1].offset, 1100);
        assert_eq!(sidx.segments[1].size, 2000);
        assert_eq!(sidx.segments[1].duration_secs(1000), 1.0);
    }

    /// A version 0 box with two references, assembled byte by byte (no
    /// helper) to pin down the wire layout, with a non-zero `first_offset`.
    #[test]
    fn parses_hand_assembled_v0_two_references() {
        let mut v = Vec::new();
        v.extend_from_slice(&0u32.to_be_bytes()); // size, patched below
        v.extend_from_slice(b"sidx");
        v.extend_from_slice(&0u32.to_be_bytes()); // version 0, flags 0
        v.extend_from_slice(&1u32.to_be_bytes()); // reference_ID
        v.extend_from_slice(&90_000u32.to_be_bytes()); // timescale
        v.extend_from_slice(&0u32.to_be_bytes()); // earliest_presentation_time
        v.extend_from_slice(&5u32.to_be_bytes()); // first_offset
        v.extend_from_slice(&0u16.to_be_bytes()); // reserved
        v.extend_from_slice(&2u16.to_be_bytes()); // reference_count
        // Reference 1: not a moof, 3000 bytes, 45 000 timescale units.
        v.extend_from_slice(&3000u32.to_be_bytes());
        v.extend_from_slice(&45_000u32.to_be_bytes());
        v.extend_from_slice(&0x8000_0000u32.to_be_bytes()); // SAP info
        // Reference 2: 2000 bytes, 90 000 timescale units.
        v.extend_from_slice(&2000u32.to_be_bytes());
        v.extend_from_slice(&90_000u32.to_be_bytes());
        v.extend_from_slice(&0x8000_0000u32.to_be_bytes()); // SAP info
        let size = v.len() as u32;
        v[0..4].copy_from_slice(&size.to_be_bytes());

        let sidx = parse(&v).expect("parses the hand-assembled box");
        assert_eq!(sidx.timescale, 90_000);
        assert_eq!(sidx.first_offset, 5);
        assert_eq!(sidx.segments.len(), 2);
        assert_eq!(sidx.segments[0].offset, 5);
        assert_eq!(sidx.segments[0].size, 3000);
        assert_eq!(sidx.segments[0].duration_secs(90_000), 0.5);
        assert_eq!(sidx.segments[1].offset, 3005);
        assert_eq!(sidx.segments[1].size, 2000);
        assert_eq!(sidx.segments[1].duration_secs(90_000), 1.0);
    }

    #[test]
    fn rejects_truncated_input() {
        let data = build_v0(&[(5000, 1000)], 0, 1000);
        let truncated = &data[..data.len() / 2];
        assert!(parse(truncated).is_err());
    }

    #[test]
    fn rejects_wrong_box_type() {
        let mut data = build_v0(&[(5000, 1000)], 0, 1000);
        data[4] = b'x';
        data[5] = b'x';
        data[6] = b'x';
        data[7] = b'x';
        assert!(parse(&data).is_err());
    }

    #[test]
    fn rejects_zero_timescale() {
        let data = build_v0(&[(5000, 1000)], 0, 0);
        assert!(parse(&data).is_err());
    }
}
