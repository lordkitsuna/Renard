//! Unit tests for the container index parsers: the MP4 side runs
//! against the redacted live fixture (the same init pushes a real
//! session delivered), the WebM side against a synthetic `Cues`.

use std::path::Path;

use crate::segment_index::{
    SegmentIndexEntry, parse_container_index, parse_mp4_sidx, parse_webm_cues, ticks_to_ms,
};
use crate::ump::{Part, UmpReader, part_type};

/// One init push per format in the live capture, as raw MP4 bytes
/// (header-id byte stripped).
fn fixture_init_pushes(file: &str) -> Vec<Vec<u8>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("testfiles")
        .join(file);
    let bytes = std::fs::read(&path).expect("live capture fixture can be read");
    let mut reader = UmpReader::new();
    reader.feed(&bytes).expect("fixture feeds cleanly");
    let mut pushes = Vec::new();
    while let Some(part) = reader.next_part().expect("fixture part decodes") {
        if part.part_type == part_type::MEDIA
            && let Some(body) = strip_header_id(&part)
            && body.len() > 8
            && &body[4..8] == b"ftyp"
        {
            pushes.push(body.to_vec());
        }
    }
    reader.finish().expect("fixture ends on a part boundary");
    pushes
}

/// A MEDIA part is `[header id][segment bytes]`.
fn strip_header_id(part: &Part) -> Option<&[u8]> {
    part.payload.split_first().map(|(_, body)| body)
}

#[test]
fn live_fixture_init_pushes_carry_the_full_sidx_timeline() {
    let pushes = fixture_init_pushes("sabr_capture_prep.ump");
    assert_eq!(pushes.len(), 2, "the capture pushed init for 2 formats");
    let mut timelines: Vec<(u64, usize, SegmentIndexEntry)> = Vec::new();
    for push in &pushes {
        let index = parse_container_index(push).expect("the init push carries a container index");
        let first = index.entries[0];
        timelines.push((index.timescale, index.entries.len(), first));
    }
    timelines.sort_by_key(|&(timescale, _, _)| timescale);
    // Audio (44.1 kHz) and video (12800) as captured 2026-12-01.
    assert_eq!(
        timelines,
        vec![
            (
                12800,
                38,
                SegmentIndexEntry {
                    size_bytes: Some(43248),
                    duration_ticks: 67072
                }
            ),
            (
                44100,
                22,
                SegmentIndexEntry {
                    size_bytes: Some(61569),
                    duration_ticks: 440320
                }
            ),
        ]
    );
}

#[test]
fn ticks_round_like_youtubes_client() {
    // 67072/12800 ticks = exactly 5240 ms.
    assert_eq!(ticks_to_ms(67072, 12800, true), 5240);
    assert_eq!(ticks_to_ms(67072, 12800, false), 5240);
    // 440320/44100 ticks = 9984.58 ms: durations round up, starts down.
    assert_eq!(ticks_to_ms(440320, 44100, true), 9985);
    assert_eq!(ticks_to_ms(440320, 44100, false), 9984);
    // A missing timescale means no usable timing.
    assert_eq!(ticks_to_ms(1000, 0, true), 0);
    assert_eq!(ticks_to_ms(1000, 0, false), 0);
}

/// Encode one EBML uint element (sizes below 127 use a 1-byte vint).
fn ebml_uint(id: &[u8], value: u32) -> Vec<u8> {
    let payload = value.to_be_bytes();
    let trimmed = &payload[payload
        .iter()
        .position(|&b| b != 0)
        .unwrap_or(payload.len() - 1)..];
    let mut out = id.to_vec();
    out.push(0x80u8 | trimmed.len() as u8);
    out.extend_from_slice(trimmed);
    out
}

/// Encode one EBML element with the given children already encoded.
fn ebml_element(id: &[u8], payload: &[u8]) -> Vec<u8> {
    let mut out = id.to_vec();
    out.push(0x80u8 | payload.len() as u8);
    out.extend_from_slice(payload);
    out
}

#[test]
fn webm_cues_yield_sizes_and_durations() {
    let id_cues = [0x1cu8, 0x53, 0xbb, 0x6b];
    let id_segment = [0x18u8, 0x53, 0x80, 0x67];
    let id_cue_point = [0xbbu8];
    let id_cue_time = [0xb3u8];
    let id_positions = [0xb7u8];
    // Standard Matroska IDs: CueTrack 0xF7 comes first (track number 1)
    // and must not be mistaken for CueClusterPosition 0xF1.
    let id_cue_track = [0xf7u8];
    let id_cluster_position = [0xf1u8];
    let cue_point = |time: u32, position: u32| {
        let mut payload = ebml_uint(&id_cue_time, time);
        let mut positions = ebml_uint(&id_cue_track, 1);
        positions.extend_from_slice(&ebml_uint(&id_cluster_position, position));
        payload.extend_from_slice(&ebml_element(&id_positions, &positions));
        ebml_element(&id_cue_point, &payload)
    };
    let mut cues_payload = Vec::new();
    for (time, position) in [(0u32, 0u32), (5000, 1000), (10000, 2500)] {
        cues_payload.extend_from_slice(&cue_point(time, position));
    }
    let cues = ebml_element(&id_cues, &cues_payload);

    // Directly, and nested in a Segment element.
    let direct = parse_webm_cues(&cues).expect("bare Cues parses");
    let wrapped = ebml_element(&id_segment, &cues);
    let nested = parse_webm_cues(&wrapped).expect("Cues inside Segment parses");
    assert_eq!(direct, nested);

    assert_eq!(direct.timescale, 1000);
    assert_eq!(
        direct.entries,
        vec![
            SegmentIndexEntry {
                size_bytes: Some(1000),
                duration_ticks: 5000,
            },
            SegmentIndexEntry {
                size_bytes: Some(1500),
                duration_ticks: 5000,
            },
            SegmentIndexEntry {
                size_bytes: None,
                duration_ticks: 0,
            },
        ]
    );
    // Plain MP4 bytes are not Cues.
    assert!(parse_webm_cues(b"\0\0\x00\x18ftypdash").is_none());
}

/// The 8-wide vint form (first byte 0x01): the marker bit is the only
/// set bit of the first byte. A u8 `0xff >> 8` shift used to panic.
#[test]
fn wide_vint_does_not_overflow() {
    // 0x01 -> width 8, value bits from the first byte: 0; then seven
    // bytes give the value.
    let data = [0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x05];
    let (value, after) = super::read_vint(&data, 0).expect("width-8 vint parses");
    assert_eq!(value, 5);
    assert_eq!(after, 8);
}

/// Hostile variable-size-integer and box-header bytes for every public
/// parser in this module: the all-`0xFF` form (the "unknown size"
/// marker), a first `0x00` byte (the widest vint form: the first byte
/// contributes no value bits; an unchecked `0xff >> 8` used to panic),
/// truncated vints, truncated element payloads, and `sidx` boxes that
/// declare more bytes than exist. Every parser must answer `None`
/// (its typed failure) and must never panic.
#[test]
fn hostile_vint_bytes_are_rejected_without_panic() {
    let hostile: &[&[u8]] = &[
        &[],                                                     // empty input
        &[0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF], // all 0xFF
        &[0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00], // first byte 0x00
        &[0x01, 0x02, 0x03],                                     // truncated width-8 vint
        &[0x40],                                                 // vint header, no payload
        &[0x18, 0x53, 0x80, 0x67, 0x44], // Segment id + size vint, no payload
        &[0x1C, 0x53, 0xBB, 0x6B, 0x8F, 0x01], // Cues id, 127-byte size, 1 byte
        &[0x00, 0x00, 0x00, 0xFF, b's', b'i', b'd', b'x'], // sidx oversize
        &[0x00, 0x00, 0x00, 0x01, b's', b'i', b'd', b'x', 0x00], // 64-bit size truncated
        // An 8-byte box, then a 64-bit size of u64::MAX: offset + size
        // must not overflow.
        &[
            0x00, 0x00, 0x00, 0x08, b'f', b'r', b'e', b'e', 0x00, 0x00, 0x00, 0x01, b's', b'i',
            b'd', b'x', 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
        ],
    ];
    for bytes in hostile {
        assert!(
            parse_container_index(bytes).is_none(),
            "parse_container_index must reject {bytes:02x?}"
        );
        assert!(
            parse_mp4_sidx(bytes).is_none(),
            "parse_mp4_sidx must reject {bytes:02x?}"
        );
        assert!(
            parse_webm_cues(bytes).is_none(),
            "parse_webm_cues must reject {bytes:02x?}"
        );
    }
}

/// A DASH WebM init push: EBML header, then the START of a Segment whose
/// declared size spans the whole file (or is unknown), holding Info and
/// Cues. The Cues must still be found (yt-sabr-4c live run, itags 243/251).
#[test]
fn webm_cues_found_in_a_truncated_segment() {
    let cue_point = |time: u32, position: u32| {
        let mut payload = ebml_uint(&[0xb3], time);
        let mut positions = ebml_uint(&[0xf7], 1);
        positions.extend_from_slice(&ebml_uint(&[0xf1], position));
        payload.extend_from_slice(&ebml_element(&[0xb7], &positions));
        ebml_element(&[0xbb], &payload)
    };
    let mut cues_payload = Vec::new();
    for (time, position) in [(0u32, 220u32), (5240, 132_140), (10_480, 262_000)] {
        cues_payload.extend_from_slice(&cue_point(time, position));
    }
    let cues = ebml_element(&[0x1c, 0x53, 0xbb, 0x6b], &cues_payload);
    let info = ebml_element(
        &[0x15, 0x49, 0xa9, 0x66],
        &ebml_uint(&[0x2a, 0xd7, 0xb1], 1_000_000),
    );
    let header = ebml_element(&[0x1a, 0x45, 0xdf, 0xa3], &ebml_uint(&[0x42, 0x86], 1));
    let mut segment_body = info;
    segment_body.extend_from_slice(&cues);
    for size_field in [
        // declared 1 MB: far more than the push holds
        vec![0x01u8, 0x00, 0x00, 0x00, 0x00, 0x0f, 0x42, 0x40],
        // unknown size (all ones)
        vec![0x01u8, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff],
    ] {
        let mut push = header.clone();
        push.extend_from_slice(&[0x18, 0x53, 0x80, 0x67]);
        push.extend_from_slice(&size_field);
        push.extend_from_slice(&segment_body);
        let index = parse_container_index(&push).expect("Cues inside a truncated Segment");
        assert_eq!(index.timescale, 1000);
        assert_eq!(index.entries.len(), 3);
        assert_eq!(index.entries[0].duration_ticks, 5240);
        assert_eq!(index.entries[0].size_bytes, Some(131_920));
    }
}
