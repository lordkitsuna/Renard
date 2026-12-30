use bytes::Bytes;

use crate::ump::{
    self, MAX_COMPACT_INT_VALUE, MAX_PART_PAYLOAD_BYTES, Part, UmpError, UmpReader, part_type,
    read_compact_int, write_compact_int,
};

fn encoded_part(part_type: u32, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    write_compact_int(u64::from(part_type), &mut out).expect("fixture part types are small");
    write_compact_int(payload.len() as u64, &mut out).expect("fixture payloads are small");
    out.extend_from_slice(payload);
    out
}

fn parse_whole(stream: &[u8]) -> Result<Vec<Part>, UmpError> {
    let mut reader = UmpReader::new();
    reader.feed(stream)?;
    let mut parts = Vec::new();
    while let Some(part) = reader.next_part()? {
        parts.push(part);
    }
    reader.finish()?;
    Ok(parts)
}

fn parse_byte_by_byte(stream: &[u8]) -> Result<Vec<Part>, UmpError> {
    let mut reader = UmpReader::new();
    let mut parts = Vec::new();
    for &byte in stream {
        reader.feed(&[byte])?;
        while let Some(part) = reader.next_part()? {
            parts.push(part);
        }
    }
    reader.finish()?;
    Ok(parts)
}

#[test]
fn compact_int_round_trips_every_boundary() {
    let boundaries: [u64; 17] = [
        0,
        127,
        128,
        191,
        192,
        223,
        224,
        239,
        240,
        16_383,
        16_384,
        2_097_151,
        2_097_152,
        268_435_455,
        268_435_456,
        u32::MAX as u64,
        MAX_COMPACT_INT_VALUE,
    ];
    for value in boundaries {
        let mut out = Vec::new();
        write_compact_int(value, &mut out).expect("boundary values are supported");
        let (decoded, used) =
            read_compact_int(&out).unwrap_or_else(|_| panic!("fixture bytes encode {value} fully"));
        assert_eq!(decoded, value, "round trip of {value} in {out:02X?}");
        assert_eq!(used, out.len(), "reader consumed all bytes of {value}");
    }
}

#[test]
fn compact_int_smallest_form_widths() {
    let widths: [(u64, usize); 5] = [
        (127, 1),
        (16_383, 2),
        (2_097_151, 3),
        (268_435_455, 4),
        (MAX_COMPACT_INT_VALUE, 5),
    ];
    for (value, expected) in widths {
        let mut out = Vec::new();
        write_compact_int(value, &mut out).expect("value is supported");
        assert_eq!(out.len(), expected, "width of {value}");
    }
}

#[test]
fn compact_int_read_accepts_documented_forms() {
    // Hand-built non-canonical forms the reader must still decode:
    // (first byte < 192): (b & 0x3F) + 64 * next byte.
    assert_eq!(read_compact_int(&[0x80, 0x02]), Ok((128, 2)));
    // (first byte < 224): (b & 0x1F) + 32 * two LE bytes.
    assert_eq!(read_compact_int(&[0xC0, 0x06, 0x00]), Ok((192, 3)));
    // (first byte < 240): (b & 0x0F) + 16 * three LE bytes.
    assert_eq!(read_compact_int(&[0xE0, 0x0E, 0x00, 0x00]), Ok((224, 4)));
    // otherwise: 1 + four LE bytes; the low nibble of the first byte is ignored.
    assert_eq!(
        read_compact_int(&[0xFE, 0xFF, 0xFF, 0xFF, 0xFF]),
        Ok((MAX_COMPACT_INT_VALUE, 5))
    );
}

#[test]
fn compact_int_rejects_overflow_and_truncation() {
    let mut out = Vec::new();
    assert_eq!(
        write_compact_int(MAX_COMPACT_INT_VALUE + 1, &mut out),
        Err(UmpError::CompactIntTooLarge)
    );
    assert_eq!(read_compact_int(&[]), Err(UmpError::Truncated));
    assert_eq!(read_compact_int(&[0x80]), Err(UmpError::Truncated));
    assert_eq!(read_compact_int(&[0xE0, 0x0E]), Err(UmpError::Truncated));
    assert_eq!(
        read_compact_int(&[0xF0, 0xFF, 0xFF]),
        Err(UmpError::Truncated)
    );
}

#[test]
fn fixture_stream_parses_identically_whole_or_byte_by_byte() {
    let mut stream = Vec::new();
    stream.extend_from_slice(&encoded_part(part_type::MEDIA_HEADER, b"header-bytes"));
    stream.extend_from_slice(&encoded_part(part_type::MEDIA, &[0x07, b'M', b'X']));
    stream.extend_from_slice(&encoded_part(part_type::MEDIA_END, b""));
    stream.extend_from_slice(&encoded_part(part_type::NEXT_REQUEST_POLICY, &[0x20, 0xFA]));
    stream.extend_from_slice(&encoded_part(77, b"opaque"));
    let expected = vec![
        Part {
            part_type: part_type::MEDIA_HEADER,
            payload: Bytes::from_static(b"header-bytes"),
        },
        Part {
            part_type: part_type::MEDIA,
            payload: Bytes::from_static(&[0x07, b'M', b'X']),
        },
        Part {
            part_type: part_type::MEDIA_END,
            payload: Bytes::new(),
        },
        Part {
            part_type: part_type::NEXT_REQUEST_POLICY,
            payload: Bytes::from_static(&[0x20, 0xFA]),
        },
        Part {
            part_type: 77,
            payload: Bytes::from_static(b"opaque"),
        },
    ];
    assert_eq!(parse_whole(&stream), Ok(expected.clone()));
    assert_eq!(parse_byte_by_byte(&stream), Ok(expected));
}

#[test]
fn truncated_header_and_payload_report_typed_errors() {
    let complete = encoded_part(part_type::MEDIA, &[1, 2, 3, 4]);
    // Partial compact int as a part type.
    assert_eq!(parse_whole(&[0x80]), Err(UmpError::Truncated));
    // Complete header, payload missing: next_part yields None, finish errors.
    let mut reader = UmpReader::new();
    reader.feed(&complete[..complete.len() - 2]).expect("small");
    assert_eq!(reader.next_part(), Ok(None));
    assert_eq!(reader.finish(), Err(UmpError::Truncated));
    // A complete stream finishes clean.
    assert_eq!(parse_whole(&complete), Ok(vec![complete_part()]));
}

fn complete_part() -> Part {
    Part {
        part_type: part_type::MEDIA,
        payload: Bytes::from_static(&[1, 2, 3, 4]),
    }
}

#[test]
fn oversize_payload_rejected_before_allocation() {
    let mut header = Vec::new();
    write_compact_int(u64::from(part_type::MEDIA), &mut header).expect("small type");
    write_compact_int(MAX_PART_PAYLOAD_BYTES + 1, &mut header).expect("size fits the int form");
    let mut reader = UmpReader::new();
    reader.feed(&header).expect("header alone is tiny");
    assert_eq!(
        reader.next_part(),
        Err(UmpError::PayloadTooLarge {
            part_type: part_type::MEDIA,
            size: MAX_PART_PAYLOAD_BYTES + 1,
            limit: MAX_PART_PAYLOAD_BYTES,
        })
    );
    // Nothing beyond the tiny header was ever buffered.
    assert!(
        reader.len() <= header.len(),
        "reader buffered {} bytes for an oversized part",
        reader.len()
    );
}

#[test]
fn custom_limit_applies() {
    let mut reader = UmpReader::with_limit(3);
    reader
        .feed(&encoded_part(part_type::MEDIA_END, b"1234"))
        .expect("tiny header");
    assert_eq!(
        reader.next_part(),
        Err(UmpError::PayloadTooLarge {
            part_type: part_type::MEDIA_END,
            size: 4,
            limit: 3,
        })
    );
}

#[test]
fn unknown_part_type_passes_through_untouched() {
    let parts = parse_whole(&encoded_part(4242, b"anything")).expect("well-formed stream");
    assert_eq!(
        parts,
        vec![Part {
            part_type: 4242,
            payload: Bytes::from_static(b"anything"),
        }]
    );
}

#[test]
fn part_type_constants_match_the_reference() {
    // Pinned against the googlevideo package's ump_part_id table.
    assert_eq!(part_type::MEDIA_HEADER, 20);
    assert_eq!(part_type::MEDIA, 21);
    assert_eq!(part_type::MEDIA_END, 22);
    assert_eq!(part_type::LIVE_METADATA, 31);
    assert_eq!(part_type::NEXT_REQUEST_POLICY, 35);
    assert_eq!(part_type::FORMAT_INITIALIZATION_METADATA, 42);
    assert_eq!(part_type::SABR_REDIRECT, 43);
    assert_eq!(part_type::SABR_ERROR, 44);
    assert_eq!(part_type::RELOAD_PLAYER_RESPONSE, 46);
    assert_eq!(part_type::SABR_CONTEXT_UPDATE, 57);
    assert_eq!(part_type::STREAM_PROTECTION_STATUS, 58);
}

#[test]
fn net_free_pseudo_random_bytes_never_panic() {
    // Deterministic LCG; every chunking either parses, waits, or errors —
    // it must never panic and never loop forever.
    let mut state: u64 = 0x2545_F491_4F6C_DD1D;
    let mut stream = Vec::new();
    for _ in 0..512 {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        stream.push((state >> 33) as u8);
    }
    for step in [1usize, 7, 64] {
        let mut reader = UmpReader::with_limit(1024);
        let mut parts = 0;
        let mut outcome: Option<UmpError> = None;
        for chunk in stream.chunks(step) {
            if let Err(err) = reader.feed(chunk) {
                outcome = Some(err);
                break;
            }
            while let Ok(Some(_part)) = reader.next_part() {
                parts += 1;
            }
        }
        if outcome.is_none() {
            let _ = reader.next_part();
            let _ = reader.finish();
        }
        assert!(
            parts <= 512,
            "absurd part count {parts} from {} bytes",
            stream.len()
        );
    }
    // Sanity: the module under test is the one we imported.
    assert_eq!(
        ump::MAX_PART_PAYLOAD_BYTES,
        MAX_PART_PAYLOAD_BYTES,
        "limit constant differs"
    );
}
