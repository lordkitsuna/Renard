use bytes::Bytes;

use crate::messages::{
    self, BufferedRange, ClientAbrState, ClientInfo, DecodedPart, FormatId,
    FormatInitializationMetadata, NextRequestPolicy, ProtectionState, SabrContext, SabrMediaHeader,
    SabrRedirect, StreamProtectionStatus, StreamerContext, VISIBILITY_VISIBLE,
    VideoPlaybackAbrRequest, classify,
};
use crate::proto::Writer;
use crate::ump::{Part, UmpReader, part_type};

fn fixture_media_header_payload() -> Vec<u8> {
    // Hand-computed SabrMediaHeader: headerId 7, videoId "dQw4w9WgXcQ",
    // itag 137, lastModified 1700000000, sequenceNumber 12,
    // bitrateBps 5000000, startMs 12000, durationMs 5000.
    vec![
        0x08, 0x07, 0x12, 0x0B, 0x64, 0x51, 0x77, 0x34, 0x77, 0x39, 0x57, 0x67, 0x58, 0x63, 0x51,
        0x18, 0x89, 0x01, 0x20, 0x80, 0xE2, 0xCF, 0xAA, 0x06, 0x48, 0x0C, 0x50, 0xC0, 0x96, 0xB1,
        0x02, 0x58, 0xE0, 0x5D, 0x60, 0x88, 0x27,
    ]
}

fn fixture_next_request_policy_payload() -> Vec<u8> {
    // backoffTimeMs 250 (f4), playbackCookie "ck" (f7).
    vec![0x20, 0xFA, 0x01, 0x3A, 0x02, 0x63, 0x6B]
}

fn minimal_request() -> VideoPlaybackAbrRequest {
    VideoPlaybackAbrRequest {
        video_playback_ustreamer_config: b"cfg".to_vec(),
        streamer_context: Some(StreamerContext {
            client_info: Some(ClientInfo {
                hl: "en".to_string(),
                client_name: 16,
                client_version: "2.0".to_string(),
                ..ClientInfo::default()
            }),
            ..StreamerContext::default()
        }),
        ..VideoPlaybackAbrRequest::default()
    }
}

#[test]
fn default_request_encodes_to_nothing() {
    assert!(VideoPlaybackAbrRequest::default().to_bytes().is_empty());
}

#[test]
fn minimal_request_matches_hand_computed_bytes() {
    // f5 bytes "cfg", then f19 streamerContext{ f1 clientInfo{ f1 "en",
    // f16 16, f17 "2.0" } }; all default fields omitted (proto3).
    let expected: [u8; 23] = [
        0x2A, 0x03, 0x63, 0x66, 0x67, 0x9A, 0x01, 0x0F, 0x0A, 0x0D, 0x0A, 0x02, 0x65, 0x6E, 0x80,
        0x01, 0x10, 0x8A, 0x01, 0x03, 0x32, 0x2E, 0x30,
    ];
    assert_eq!(minimal_request().to_bytes(), expected);
}

fn full_request() -> VideoPlaybackAbrRequest {
    VideoPlaybackAbrRequest {
        client_abr_state: Some(ClientAbrState {
            viewport_width: 1920,
            viewport_height: 1080,
            sticky_resolution: 0,
            bandwidth_estimate: 5_000_000,
            player_time_ms: 45_000,
            visibility: VISIBILITY_VISIBLE,
            playback_rate: 1.0,
            enabled_track_types: 3,
            drc_enabled: true,
            audio_track_id: "en".to_string(),
            byte_budget_audio_bytes: 1_048_576,
            byte_budget_video_bytes: 2_097_152,
            browser: None,
        }),
        initialization_format_ids: vec![FormatId {
            itag: 140,
            last_modified: 1_700_000_000,
            xtags: String::new(),
        }],
        buffered_ranges: vec![BufferedRange {
            format: FormatId {
                itag: 251,
                ..FormatId::default()
            },
            start_time_ms: 5_000,
            duration_ms: 10_000,
            start_segment_index: Some(5),
            end_segment_index: Some(6),
        }],
        media_start_time_ms: Some(30_000),
        video_playback_ustreamer_config: vec![0xAA, 0xBB],
        selected_audio_format_ids: vec![FormatId {
            itag: 251,
            ..FormatId::default()
        }],
        selected_video_format_ids: vec![FormatId {
            itag: 137,
            last_modified: 0,
            xtags: "DASH".to_string(),
        }],
        selected_caption_format_ids: Vec::new(),
        streamer_context: Some(StreamerContext {
            client_info: Some(ClientInfo {
                hl: "en-US".to_string(),
                device_make: "Apple".to_string(),
                device_model: String::new(),
                client_name: 3,
                client_version: "1.0".to_string(),
                os_name: "iOS".to_string(),
                os_version: "17".to_string(),
            }),
            po_token: vec![0x01, 0x02],
            playback_cookie: b"ck".to_vec(),
            sabr_contexts: vec![SabrContext {
                context_type: 1,
                value: b"C".to_vec(),
            }],
            unsent_sabr_context_types: vec![2, 3],
        }),
        last_video_itag: 137,
        last_audio_itag: 251,
        browser_encoding: false,
    }
}

#[test]
fn full_request_matches_hand_computed_bytes() {
    // Every field above, in ascending field-number order, computed
    // independently from the wire-format tables in sabr-wire.md.
    let expected: [u8; 172] = [
        0x0A, 0x32, 0x90, 0x01, 0x80, 0x0F, 0x98, 0x01, 0xB8, 0x08, 0xB8, 0x01, 0xC0, 0x96, 0xB1,
        0x02, 0xE0, 0x01, 0xC8, 0xDF, 0x02, 0x90, 0x02, 0x01, 0x9D, 0x02, 0x00, 0x00, 0x80, 0x3F,
        0xC0, 0x02, 0x03, 0xF0, 0x02, 0x01, 0xAA, 0x04, 0x02, 0x65, 0x6E, 0xD0, 0x04, 0x80, 0x80,
        0x40, 0xD8, 0x04, 0x80, 0x80, 0x80, 0x01, 0x12, 0x09, 0x08, 0x8C, 0x01, 0x10, 0x80, 0xE2,
        0xCF, 0xAA, 0x06, 0x1A, 0x0F, 0x0A, 0x03, 0x08, 0xFB, 0x01, 0x10, 0x88, 0x27, 0x18, 0x90,
        0x4E, 0x20, 0x05, 0x28, 0x06, 0x20, 0xB0, 0xEA, 0x01, 0x2A, 0x02, 0xAA, 0xBB, 0x82, 0x01,
        0x03, 0x08, 0xFB, 0x01, 0x8A, 0x01, 0x09, 0x08, 0x89, 0x01, 0x1A, 0x04, 0x44, 0x41, 0x53,
        0x48, 0x9A, 0x01, 0x37, 0x0A, 0x22, 0x0A, 0x05, 0x65, 0x6E, 0x2D, 0x55, 0x53, 0x62, 0x05,
        0x41, 0x70, 0x70, 0x6C, 0x65, 0x80, 0x01, 0x03, 0x8A, 0x01, 0x03, 0x31, 0x2E, 0x30, 0x92,
        0x01, 0x03, 0x69, 0x4F, 0x53, 0x9A, 0x01, 0x02, 0x31, 0x37, 0x12, 0x02, 0x01, 0x02, 0x1A,
        0x02, 0x63, 0x6B, 0x2A, 0x05, 0x08, 0x01, 0x12, 0x01, 0x43, 0x30, 0x02, 0x30, 0x03, 0xB0,
        0x01, 0x89, 0x01, 0xB8, 0x01, 0xFB, 0x01,
    ];
    assert_eq!(full_request().to_bytes(), expected);
}

#[test]
fn media_header_fixture_decodes_to_expected_fields() {
    let header =
        SabrMediaHeader::from_bytes(&fixture_media_header_payload()).expect("fixture is valid");
    assert_eq!(header.header_id, 7);
    assert_eq!(header.video_id, "dQw4w9WgXcQ");
    assert_eq!(header.itag, 137);
    assert_eq!(header.last_modified, 1_700_000_000);
    assert_eq!(header.xtags, "");
    assert_eq!(header.start_byte_range, 0);
    assert_eq!(header.compression_type, 0);
    assert!(!header.is_initialization_segment, "flag not set");
    assert_eq!(header.sequence_number, 12);
    assert_eq!(header.bitrate_bps, 5_000_000);
    assert_eq!(header.start_ms, 12_000);
    assert_eq!(header.duration_ms, 5_000);
}

#[test]
fn next_request_policy_fixture_decodes() {
    let policy = NextRequestPolicy::from_bytes(&fixture_next_request_policy_payload())
        .expect("fixture is valid");
    assert_eq!(policy.backoff_ms, 250);
    assert_eq!(policy.playback_cookie, b"ck");
}

#[test]
fn protection_status_maps_documented_states() {
    for (status, expected) in [
        (1, ProtectionState::Ok),
        (2, ProtectionState::AttestationPending),
        (3, ProtectionState::Protected),
        (9, ProtectionState::Unknown(9)),
    ] {
        let mut writer = Writer::new();
        writer.put_varint(1, u64::from(status as u32));
        writer.put_varint(2, 3);
        let decoded =
            StreamProtectionStatus::from_bytes(&writer.into_bytes()).expect("fixture is valid");
        assert_eq!(decoded.status, status);
        assert_eq!(decoded.max_retries, 3);
        assert_eq!(decoded.state(), expected);
    }
}

#[test]
fn redirect_and_error_payloads_decode() {
    let mut writer = Writer::new();
    writer.put_string(1, "https://sink.example/sabr");
    let redirect = messages::SabrRedirect::from_bytes(&writer.into_bytes()).expect("fixture");
    assert_eq!(redirect.url, "https://sink.example/sabr");

    let mut writer = Writer::new();
    writer.put_string(1, "REQUESTED_FORMATS_UNAVAILABLE");
    writer.put_varint(2, 403);
    let error = messages::SabrError::from_bytes(&writer.into_bytes()).expect("fixture");
    assert_eq!(error.error_type, "REQUESTED_FORMATS_UNAVAILABLE");
    assert_eq!(error.code, 403);
}

#[test]
fn format_initialization_metadata_decodes_end_segment() {
    let mut format = Writer::new();
    format.put_int32(1, 140);
    format.put_varint(2, 1_700_000_000);
    let mut writer = Writer::new();
    writer.put_string(1, "abc");
    writer.put_message(2, &format);
    writer.put_int64(3, 61_000);
    writer.put_int64(4, 12);
    writer.put_string(5, "video/mp4");
    let metadata =
        FormatInitializationMetadata::from_bytes(&writer.into_bytes()).expect("fixture is valid");
    assert_eq!(metadata.video_id, "abc");
    assert_eq!(
        metadata.format,
        Some(FormatId {
            itag: 140,
            last_modified: 1_700_000_000,
            xtags: String::new(),
        })
    );
    assert_eq!(metadata.end_time_ms, Some(61_000));
    assert_eq!(metadata.end_segment_num, Some(12));
    assert_eq!(metadata.mime_type, "video/mp4");

    // Without the optional end segment.
    let mut writer = Writer::new();
    writer.put_string(1, "abc");
    let metadata =
        FormatInitializationMetadata::from_bytes(&writer.into_bytes()).expect("fixture is valid");
    assert_eq!(metadata.end_time_ms, None);
    assert_eq!(metadata.end_segment_num, None);
}

#[test]
fn format_id_round_trips() {
    let format = FormatId {
        itag: 302,
        last_modified: 1_700_000_001,
        xtags: "DASH,live=1".to_string(),
    };
    let decoded = FormatId::from_bytes(&format.to_bytes()).expect("round trip is valid");
    assert_eq!(decoded, format);
}

fn encoded_part(part_type: u32, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    crate::ump::write_compact_int(u64::from(part_type), &mut out).expect("small type");
    crate::ump::write_compact_int(payload.len() as u64, &mut out).expect("small size");
    out.extend_from_slice(payload);
    out
}

#[test]
fn interleaved_stream_classifies_into_typed_parts() {
    let mut stream = Vec::new();
    stream.extend_from_slice(&encoded_part(
        part_type::MEDIA_HEADER,
        &fixture_media_header_payload(),
    ));
    stream.extend_from_slice(&encoded_part(part_type::MEDIA, &[0x07, b'M', b'X']));
    stream.extend_from_slice(&encoded_part(
        part_type::NEXT_REQUEST_POLICY,
        &fixture_next_request_policy_payload(),
    ));
    stream.extend_from_slice(&encoded_part(part_type::MEDIA_END, b""));
    stream.extend_from_slice(&encoded_part(1234, b"future"));

    let mut reader = UmpReader::new();
    reader.feed(&stream).expect("fixture is small");
    let mut decoded = Vec::new();
    while let Some(part) = reader.next_part().expect("fixture is valid") {
        decoded.push(classify(part.part_type, &part.payload).expect("fixture decodes"));
    }
    reader.finish().expect("fixture is complete");

    match &decoded[0] {
        DecodedPart::MediaHeader(header) => {
            assert_eq!(header.header_id, 7, "first part is the header");
            assert_eq!(header.itag, 137);
        }
        other => panic!("expected MEDIA_HEADER first, got {other:?}"),
    }
    assert_eq!(
        decoded[1],
        DecodedPart::Media {
            header_id: 7,
            bytes: Bytes::from_static(b"MX"),
        },
    );
    match &decoded[2] {
        DecodedPart::NextRequestPolicy(policy) => {
            assert_eq!(policy.backoff_ms, 250);
            assert_eq!(policy.playback_cookie, b"ck");
        }
        other => panic!("expected NEXT_REQUEST_POLICY, got {other:?}"),
    }
    assert_eq!(decoded[3], DecodedPart::MediaEnd);
    assert_eq!(
        decoded[4],
        DecodedPart::Unknown {
            part_type: 1234,
            payload: Bytes::from_static(b"future"),
        },
    );
}

#[test]
fn media_part_without_header_id_is_truncated() {
    assert_eq!(
        classify(part_type::MEDIA, &Bytes::new()),
        Err(crate::proto::ProtoError::Truncated)
    );
}

#[test]
fn reload_player_response_is_typed() {
    let part = Part {
        part_type: part_type::RELOAD_PLAYER_RESPONSE,
        payload: Bytes::new(),
    };
    assert_eq!(
        classify(part.part_type, &part.payload),
        Ok(DecodedPart::ReloadPlayerResponse)
    );
}

#[test]
fn malformed_payloads_error_instead_of_panicking() {
    // Truncations of a valid media header, and of every control payload:
    // each must return Ok or Err without panicking.
    let valid = [
        (part_type::MEDIA_HEADER, fixture_media_header_payload()),
        (
            part_type::NEXT_REQUEST_POLICY,
            fixture_next_request_policy_payload(),
        ),
        (part_type::MEDIA, vec![0x07, 0x2A]),
        (part_type::MEDIA_END, Vec::new()),
    ];
    for (kind, bytes) in valid {
        for cut in 0..=bytes.len() {
            let _ = classify(kind, &Bytes::copy_from_slice(&bytes[..cut]));
        }
    }
    // Pseudo-random payloads for every known part type.
    let mut state: u64 = 0x1234_5678_9ABC_DEF0;
    let kinds = [
        part_type::MEDIA_HEADER,
        part_type::MEDIA,
        part_type::MEDIA_END,
        part_type::NEXT_REQUEST_POLICY,
        part_type::STREAM_PROTECTION_STATUS,
        part_type::SABR_REDIRECT,
        part_type::SABR_ERROR,
        part_type::FORMAT_INITIALIZATION_METADATA,
        part_type::RELOAD_PLAYER_RESPONSE,
        999,
    ];
    for _ in 0..64 {
        let mut payload = Vec::new();
        for _ in 0..24 {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            payload.push((state >> 33) as u8);
        }
        for &kind in &kinds {
            let _ = classify(kind, &Bytes::copy_from_slice(&payload));
        }
        let _ = SabrMediaHeader::from_bytes(&payload);
        let _ = NextRequestPolicy::from_bytes(&payload);
        let _ = FormatInitializationMetadata::from_bytes(&payload);
    }
}

#[test]
fn pushed_media_header_times_from_time_range() {
    // The shape of a real pushed-segment header (live capture
    // 2026-12-01): fields 11/12 absent, timing in field 15.
    let mut format = Writer::new();
    format.put_varint(1, 394);
    format.put_varint(2, 1_766_961_689_433_204);
    let mut time_range = Writer::new();
    time_range.put_varint(1, 67_072);
    time_range.put_varint(2, 66_048);
    time_range.put_varint(3, 12_800);
    let mut writer = Writer::new();
    writer.put_varint(1, 4); // headerId
    writer.put_string(2, "dQw4w9WgXcQ");
    writer.put_varint(3, 394); // itag
    writer.put_varint(6, 46_524); // start byte range
    writer.put_bool(8, false);
    writer.put_varint(9, 2); // sequence number
    writer.put_bytes(13, &format.into_bytes());
    writer.put_int64(14, 42_613); // segment length bytes
    writer.put_bytes(15, &time_range.into_bytes());

    let header = SabrMediaHeader::from_bytes(&writer.into_bytes()).expect("header decodes");
    assert_eq!(header.start_ms, 0);
    assert_eq!(header.duration_ms, 0);
    assert_eq!(header.resolved_start_ms(), 5240); // 67072/12800
    assert_eq!(header.resolved_duration_ms(), 5160); // 66048/12800
    assert_eq!(header.segment_length_bytes, Some(42_613));
    let format_id = header.format_id.expect("header carries the format");
    assert_eq!(format_id.itag, 394);
}

#[test]
fn stated_millisecond_fields_win_over_time_range() {
    let mut time_range = Writer::new();
    time_range.put_varint(1, 67_072);
    time_range.put_varint(2, 66_048);
    time_range.put_varint(3, 12_800);
    let mut writer = Writer::new();
    writer.put_int64(11, 12_345);
    writer.put_int64(12, 6_789);
    writer.put_bytes(15, &time_range.into_bytes());

    let header = SabrMediaHeader::from_bytes(&writer.into_bytes()).expect("header decodes");
    assert_eq!(header.resolved_start_ms(), 12_345);
    assert_eq!(header.resolved_duration_ms(), 6_789);
}

#[test]
fn format_initialization_metadata_carries_ranges_and_tick_ends() {
    let mut init_range = Writer::new();
    init_range.put_varint(1, 0);
    init_range.put_varint(2, 699);
    let mut index_range = Writer::new();
    index_range.put_varint(1, 700);
    index_range.put_varint(2, 1_187);
    let mut format = Writer::new();
    format.put_varint(1, 394);
    let mut writer = Writer::new();
    writer.put_string(1, "dQw4w9WgXcQ");
    writer.put_bytes(2, &format.into_bytes());
    writer.put_int64(3, 213_040);
    writer.put_int64(4, 38);
    writer.put_string(5, "video/mp4; codecs=\"av01.0.00M.08\"");
    writer.put_bytes(6, &init_range.into_bytes());
    writer.put_bytes(7, &index_range.into_bytes());
    writer.put_int64(9, 2_726_912);
    writer.put_int64(10, 12_800);

    let metadata =
        FormatInitializationMetadata::from_bytes(&writer.into_bytes()).expect("metadata decodes");
    assert_eq!(metadata.end_time_ms, Some(213_040));
    assert_eq!(metadata.end_segment_num, Some(38));
    assert_eq!(
        metadata.init_segment_range,
        Some(crate::messages::ByteRange { start: 0, end: 699 })
    );
    assert_eq!(
        metadata.index_range,
        Some(crate::messages::ByteRange {
            start: 700,
            end: 1_187
        })
    );
    assert_eq!(metadata.end_time_ticks, Some(2_726_912));
    assert_eq!(metadata.end_time_timescale, Some(12_800));
}

#[test]
fn sticky_resolution_encodes_as_field_21() {
    // `stickyResolution` (googlevideo 5.0.1 client_abr_state.js field 21):
    // tag 21<<3|0 = 168 -> 0xA8 0x01, value 720 -> varint 0xD0 0x05; the
    // state rides in request field 1 (tag 0x0A, length 10); the default
    // playback rate 1.0 is always present (f35 fixed32 0x3F800000).
    let request = VideoPlaybackAbrRequest {
        client_abr_state: Some(ClientAbrState {
            sticky_resolution: 720,
            ..Default::default()
        }),
        ..Default::default()
    };
    assert_eq!(
        request.to_bytes(),
        [
            0x0A, 0x0A, 0xA8, 0x01, 0xD0, 0x05, 0x9D, 0x02, 0x00, 0x00, 0x80, 0x3F
        ]
    );
}

#[test]
fn secret_fields_never_reach_debug_output() {
    let context = StreamerContext {
        po_token: b"POTOKENBYTES".to_vec(),
        playback_cookie: b"COOKIEBYTES".to_vec(),
        ..StreamerContext::default()
    };
    let policy = NextRequestPolicy {
        backoff_ms: 5,
        playback_cookie: b"COOKIEBYTES".to_vec(),
    };
    let redirect = SabrRedirect {
        url: "https://rr1.googlevideo.com/videoplayback?sig=SIGNEDQUERY".to_owned(),
    };
    let printed = format!("{context:?} {policy:?} {redirect:?}");
    for secret in ["POTOKENBYTES", "COOKIEBYTES", "SIGNEDQUERY"] {
        assert!(
            !printed.contains(secret),
            "{secret} is not printed: {printed}"
        );
    }
    assert!(
        printed.contains("rr1.googlevideo.com"),
        "the redirect host stays readable"
    );
}
