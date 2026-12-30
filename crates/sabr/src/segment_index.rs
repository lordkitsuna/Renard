//! Pre-manifest segment indices: the complete per-format segment list
//! that a SABR init push carries before any media segment arrives.
//!
//! A SABR push per format is `init ‖ index ‖ segments…` (see
//! `docs/inventory/sabr-wire.md`, live capture 2026-12-01): the init
//! blob holds the MP4 `moov` plus a `sidx` box whose reference entries
//! give the exact size and duration of every following segment, so the
//! whole timeline is known at init time. WebM pushes index with an
//! EBML `Cues` element instead; its cue points give cluster boundaries
//! (durations derived from consecutive `CueTime`s, sizes from
//! consecutive cluster positions).
//!
//! Both parsers return the same [`SegmentIndex`]: an ordered list of
//! sizes and durations in the container's own tick units.

#[cfg(test)]
#[path = "segment_index_tests.rs"]
mod segment_index_tests;

/// One referenced segment: exact byte size and duration in container
/// ticks. The final WebM cue has no following cluster, so its size is
/// `None` (MP4 `sidx` sizes are always known).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SegmentIndexEntry {
    /// Segment size in bytes, when the index states it.
    pub size_bytes: Option<u64>,
    /// Segment duration in container ticks.
    pub duration_ticks: u64,
}

/// A parsed index: entries in segment order plus the timescale that
/// turns their ticks into milliseconds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SegmentIndex {
    /// Ticks per second of `duration_ticks`.
    pub timescale: u64,
    /// One entry per referenced segment, first media segment first.
    pub entries: Vec<SegmentIndexEntry>,
}

/// Convert container ticks to milliseconds, saturating at `i64::MAX`.
/// `round_up` should be true for durations and false for start times
/// (YouTube's own client rounds durations up and starts down).
pub fn ticks_to_ms(ticks: u64, timescale: u64, round_up: bool) -> i64 {
    if timescale == 0 {
        return 0;
    }
    let scaled = u128::from(ticks) * 1000;
    let divisor = u128::from(timescale);
    let value = if scaled % divisor == 0 || !round_up {
        scaled / divisor
    } else {
        scaled / divisor + 1
    };
    i64::try_from(value).unwrap_or(i64::MAX)
}

/// Parse a container index from the init/index bytes of a push: an MP4
/// `sidx` box (searched at the top level) or a WebM `Cues` element.
/// Returns `None` when neither parses.
pub fn parse_container_index(data: &[u8]) -> Option<SegmentIndex> {
    parse_mp4_sidx(data).or_else(|| parse_webm_cues(data))
}

/// Parse the first MP4 `sidx` box found at the top level of `data`.
/// Entries keep the box's timescale; the last word of each 12-byte
/// entry is constant in every capture (meaning unknown) and ignored.
pub fn parse_mp4_sidx(data: &[u8]) -> Option<SegmentIndex> {
    let mut offset = 0usize;
    while offset + 8 <= data.len() {
        let size_word = u32::from_be_bytes(data[offset..offset + 4].try_into().ok()?);
        let kind = &data[offset + 4..offset + 8];
        let mut header = 8usize;
        let mut size = u64::from(size_word);
        if size_word == 1 {
            if offset + 16 > data.len() {
                return None;
            }
            size = u64::from_be_bytes(data[offset + 8..offset + 16].try_into().ok()?);
            header = 16;
        } else if size_word == 0 {
            size = (data.len() - offset) as u64;
        }
        // A hostile 64-bit `largesize` must not overflow the end check.
        if size < 8
            || (offset as u64)
                .checked_add(size)
                .is_none_or(|end| end > data.len() as u64)
        {
            return None;
        }
        if kind == b"sidx" {
            return parse_sidx_box(&data[offset..offset + size as usize], header);
        }
        offset += size as usize;
    }
    None
}

/// Parse one complete `sidx` box (`header` is the box header length).
fn parse_sidx_box(bytes: &[u8], header: usize) -> Option<SegmentIndex> {
    let version = *bytes.get(header)?;
    if version > 1 {
        return None;
    }
    // After header+version/flags: reference_ID(4), timescale(4), then
    // earliest_presentation_time and first_offset (4 bytes each for v0,
    // 8 each for v1), reserved(2), reference_count(2).
    let fixed = if version == 0 { 4 + 4 } else { 8 + 8 };
    let timescale_at = header + 4 + 4;
    let count_at = timescale_at + 4 + fixed + 2;
    let entries_at = count_at + 2;
    if bytes.len() < entries_at {
        return None;
    }
    let timescale = u64::from(u32::from_be_bytes(
        bytes[timescale_at..timescale_at + 4].try_into().ok()?,
    ));
    let reference_count =
        u16::from_be_bytes(bytes[count_at..count_at + 2].try_into().ok()?) as usize;
    if timescale == 0 || reference_count == 0 || bytes.len() < entries_at + reference_count * 12 {
        return None;
    }
    let mut entries = Vec::with_capacity(reference_count);
    for index in 0..reference_count {
        let entry = &bytes[entries_at + index * 12..entries_at + index * 12 + 12];
        // Low 31 bits of the first word are the reference size; the top
        // bit is the reference-type flag (0 for media segments).
        let word = u32::from_be_bytes(entry[..4].try_into().ok()?);
        let size_bytes = u64::from(word & 0x7fff_ffff);
        let duration_ticks = u64::from(u32::from_be_bytes(entry[4..8].try_into().ok()?));
        entries.push(SegmentIndexEntry {
            size_bytes: Some(size_bytes),
            duration_ticks,
        });
    }
    Some(SegmentIndex { timescale, entries })
}

/// EBML element id constants (stored with their width marker byte).
const ID_SEGMENT: &[u8] = &[0x18, 0x53, 0x80, 0x67];
const ID_CUES: &[u8] = &[0x1c, 0x53, 0xbb, 0x6b];
const ID_CUE_POINT: &[u8] = &[0xbb];
const ID_CUE_TIME: &[u8] = &[0xb3];
const ID_CUE_TRACK_POSITIONS: &[u8] = &[0xb7];
const ID_CUE_CLUSTER_POSITION: &[u8] = &[0xf1];

/// Parse the first WebM `Cues` element found at the top level of
/// `data`, inside a top-level `Segment`, or as `data` itself. Cue times
/// use the Segment timecode scale, whose default is 1 ms, so timescale
/// 1000 is reported. Sizes come from consecutive
/// `CueClusterPosition`s; the last entry's size is `None`.
pub fn parse_webm_cues(data: &[u8]) -> Option<SegmentIndex> {
    find_cues(data, 1).and_then(parse_cues)
}

/// Read an EBML variable-size integer (marker bit masked off) starting
/// at `at`: returns `(value, position after the integer)`.
fn read_vint(data: &[u8], at: usize) -> Option<(u64, usize)> {
    let &first = data.get(at)?;
    let length = usize::try_from(first.leading_zeros() + 1)
        .unwrap_or(8)
        .min(8);
    if at + length > data.len() {
        return None;
    }
    // Width 8: the marker bit is the first byte's only set bit, so the
    // byte contributes no value bits (`0xff >> 8` would overflow u8).
    let mask = if length >= 8 { 0 } else { 0xff >> length };
    let mut value = u64::from(first & mask);
    for &byte in &data[at + 1..at + length] {
        value = (value << 8) | u64::from(byte);
    }
    Some((value, at + length))
}

/// Read an EBML element id (kept verbatim, marker bit included).
fn read_id(data: &[u8], at: usize) -> Option<(&[u8], usize)> {
    let &first = data.get(at)?;
    let length = usize::try_from(first.leading_zeros() + 1)
        .unwrap_or(4)
        .min(4);
    if at + length > data.len() {
        return None;
    }
    Some((&data[at..at + length], at + length))
}

/// Read an unsigned EBML integer payload as a value.
fn read_uint(payload: &[u8]) -> u64 {
    payload
        .iter()
        .fold(0u64, |value, &byte| (value << 8) | u64::from(byte))
}

/// Walk EBML elements at the top level of `data`, descending at most
/// `depth` levels to find a `Cues` element; returns its raw bytes
/// (id + size + payload).
fn find_cues(data: &[u8], depth: u8) -> Option<&[u8]> {
    let mut at = 0usize;
    while at < data.len() {
        let (id, after_id) = read_id(data, at)?;
        if id == ID_CUES && at == 0 {
            // `data` is the Cues element itself.
            return Some(data);
        }
        let (size, after_size) = read_vint(data, after_id)?;
        // The all-ones size means "unknown/streaming".
        let unknown = size == (1u64 << (7 * (after_size - after_id))) - 1;
        let declared_end = after_size.checked_add(usize::try_from(size).ok()?);
        if depth > 0 && id == ID_SEGMENT {
            // A DASH init push holds only the start of the Segment (its
            // declared size spans the whole file, or is unknown): search
            // the bytes that are here.
            let end = match declared_end {
                Some(end) if !unknown && end <= data.len() => end,
                _ => data.len(),
            };
            return find_cues(&data[after_size..end], depth - 1);
        }
        let end = match declared_end {
            Some(end) if !unknown && end <= data.len() => end,
            _ => return None,
        };
        if id == ID_CUES {
            return Some(&data[at..end]);
        }
        at = end;
    }
    None
}

/// Parse a raw `Cues` element into a segment index.
fn parse_cues(cues: &[u8]) -> Option<SegmentIndex> {
    let (_id, after_id) = read_id(cues, 0)?;
    let (_size, payload_at) = read_vint(cues, after_id)?;
    let mut points: Vec<(u64, u64)> = Vec::new(); // (cue_time, position)
    let mut at = payload_at;
    while at < cues.len() {
        let (id, after_id) = read_id(cues, at)?;
        let (size, after_size) = read_vint(cues, after_id)?;
        if after_size.checked_add(size as usize)? > cues.len() {
            return None;
        }
        let end = after_size + size as usize;
        if id == ID_CUE_POINT {
            let (time, position) = parse_cue_point(&cues[after_size..end])?;
            points.push((time, position));
        }
        at = end;
    }
    if points.len() < 2 {
        return None;
    }
    points.sort_by_key(|&(time, _)| time);
    let mut entries = Vec::with_capacity(points.len());
    for index in 0..points.len() {
        match points.get(index + 1) {
            // The final cue covers an unknown run: no size, no duration.
            None => entries.push(SegmentIndexEntry {
                size_bytes: None,
                duration_ticks: 0,
            }),
            Some(next) => entries.push(SegmentIndexEntry {
                size_bytes: next.1.checked_sub(points[index].1),
                duration_ticks: next.0.checked_sub(points[index].0)?,
            }),
        }
    }
    Some(SegmentIndex {
        timescale: 1000,
        entries,
    })
}

/// Parse one `CuePoint`: its `CueTime` and cluster position.
fn parse_cue_point(point: &[u8]) -> Option<(u64, u64)> {
    let mut time = 0u64;
    let mut position = 0u64;
    let mut at = 0usize;
    while at < point.len() {
        let (id, after_id) = read_id(point, at)?;
        let (size, after_size) = read_vint(point, after_id)?;
        if after_size.checked_add(size as usize)? > point.len() {
            return None;
        }
        let end = after_size + size as usize;
        let payload = &point[after_size..end];
        if id == ID_CUE_TIME {
            time = read_uint(payload);
        } else if id == ID_CUE_TRACK_POSITIONS {
            position = parse_cluster_position(payload).unwrap_or(0);
        }
        at = end;
    }
    Some((time, position))
}

/// Parse the `CueClusterPosition` inside a `CueTrackPositions`.
fn parse_cluster_position(payload: &[u8]) -> Option<u64> {
    let mut at = 0usize;
    while at < payload.len() {
        let (id, after_id) = read_id(payload, at)?;
        let (size, after_size) = read_vint(payload, after_id)?;
        if after_size.checked_add(size as usize)? > payload.len() {
            return None;
        }
        let end = after_size + size as usize;
        if id == ID_CUE_CLUSTER_POSITION {
            return Some(read_uint(&payload[after_size..end]));
        }
        at = end;
    }
    None
}
