//! Unit tests for the container index parsers: the MP4 side runs
//! against the redacted live fixture (the same init pushes a real
//! session delivered), the WebM side against a synthetic `Cues`.

use std::path::Path;

use crate::segment_index::{
    SegmentIndexEntry, parse_container_index, parse_webm_cues, ticks_to_ms,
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
    let id_cluster_position = [0xf7u8];
    let cue_point = |time: u32, position: u32| {
        let mut payload = ebml_uint(&id_cue_time, time);
        payload.extend_from_slice(&ebml_element(
            &id_positions,
            &ebml_uint(&id_cluster_position, position),
        ));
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
