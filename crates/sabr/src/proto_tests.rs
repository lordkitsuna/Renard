use crate::proto::{
    MAX_LENGTH_DELIMITED_BYTES, MAX_NESTING_DEPTH, ProtoError, Reader, Value, Writer,
};

#[test]
fn writer_and_reader_round_trip_every_wire_type() {
    let mut writer = Writer::new();
    writer.put_varint(1, 300);
    writer.put_bool(2, true);
    writer.put_int32(3, -7);
    writer.put_int64(4, -1);
    writer.put_float(5, 0.5);
    writer.put_fixed32(6, 0xDEAD_BEEF);
    writer.put_fixed64(7, 0x0102_0304_0506_0708);
    writer.put_bytes(8, b"bytes");
    writer.put_string(9, "str");
    let mut child = Writer::new();
    child.put_varint(1, 42);
    writer.put_message(10, &child);

    let bytes = writer.into_bytes();
    let reader = Reader::new(&bytes);
    let mut seen: Vec<(u32, u8)> = Vec::new();
    for item in reader {
        let (field, value) = item.expect("fixture message is valid");
        seen.push((
            field,
            match value {
                Value::Varint(_) => 0,
                Value::Fixed64(_) => 1,
                Value::LengthDelimited(_) => 2,
                Value::Fixed32(_) => 5,
            },
        ));
        match (field, value) {
            (1, Value::Varint(v)) => assert_eq!(v, 300),
            (2, Value::Varint(v)) => assert_eq!(v, 1),
            (3, Value::Varint(v)) => assert_eq!(v, (-7i32) as u32 as u64, "negative int32 field"),
            (4, Value::Varint(v)) => assert_eq!(v as i64, -1),
            (5, Value::Fixed32(v)) => {
                assert_eq!(f32::from_bits(v), 0.5, "float field 5");
            }
            (6, Value::Fixed32(v)) => assert_eq!(v, 0xDEAD_BEEF),
            (7, Value::Fixed64(v)) => assert_eq!(v, 0x0102_0304_0506_0708),
            (8, Value::LengthDelimited(v)) => assert_eq!(v, b"bytes"),
            (9, Value::LengthDelimited(v)) => assert_eq!(v, b"str"),
            (10, Value::LengthDelimited(v)) => {
                let mut nested = Reader::new(&bytes).enter(v).expect("fixture nests once");
                assert_eq!(nested.depth(), 1);
                let (nf, nv) = nested
                    .next()
                    .expect("child has one field")
                    .expect("child is valid");
                assert_eq!((nf, nv), (1, Value::Varint(42)));
                assert!(nested.next().is_none(), "child has no more fields");
            }
            (other, _) => panic!("unexpected field {other} in fixture"),
        }
    }
    assert_eq!(seen.len(), 10, "every written field was read back");
}

#[test]
fn unknown_fields_are_yielded_not_rejected() {
    let mut writer = Writer::new();
    writer.put_varint(7, 1);
    writer.put_varint(1234, 2); // "unknown" to us; must still be yielded
    let bytes = writer.into_bytes();
    let reader = Reader::new(&bytes);
    let mut fields = Vec::new();
    for item in reader {
        let (field, _) = item.expect("fixture message is valid");
        fields.push(field);
    }
    assert_eq!(fields, vec![7, 1234]);
}

#[test]
fn malformed_input_is_rejected_with_typed_errors() {
    let cases: Vec<(&str, Vec<u8>, ProtoError)> = vec![
        ("tag varint cut short", vec![0x80], ProtoError::Truncated),
        ("value varint cut short", vec![0x08], ProtoError::Truncated),
        (
            "field number zero",
            vec![0x00],
            ProtoError::InvalidFieldNumber(0),
        ),
        (
            "group start",
            vec![0x0B],
            ProtoError::UnsupportedWireType(3),
        ),
        ("group end", vec![0x0C], ProtoError::UnsupportedWireType(4)),
        (
            "length beyond input",
            vec![0x0A, 0x05, b'a', b'b'],
            ProtoError::Truncated,
        ),
        (
            "fixed32 cut short",
            vec![0x0D, 0x01, 0x02],
            ProtoError::Truncated,
        ),
        (
            "fixed64 cut short",
            vec![0x09, 0x01, 0x02],
            ProtoError::Truncated,
        ),
        (
            "varint 11 bytes long",
            vec![
                0x08, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x01,
            ],
            ProtoError::VarintTooLong,
        ),
        (
            "field number at 1 << 29",
            vec![0x80, 0x80, 0x80, 0x80, 0x10],
            ProtoError::InvalidFieldNumber(1 << 29),
        ),
        (
            // Field number (1 << 32) + 1: a u32 cast would wrap it to the
            // valid field 1.
            "field number past u32",
            vec![0x88, 0x80, 0x80, 0x80, 0x80, 0x01],
            ProtoError::InvalidFieldNumber(u32::MAX),
        ),
    ];
    for (name, bytes, expected) in cases {
        let mut reader = Reader::new(&bytes);
        let outcome = reader
            .next()
            .unwrap_or_else(|| panic!("{name}: reader yielded nothing"));
        assert_eq!(outcome, Err(expected), "case: {name}");
    }
}

#[test]
fn length_delimited_above_cap_is_rejected() {
    // Tag for field 1 wire type 2, then a varint length above the cap.
    let mut bytes = vec![0x0A];
    let oversized = MAX_LENGTH_DELIMITED_BYTES as u64 + 1;
    let mut v = oversized;
    loop {
        let byte = (v & 0x7F) as u8;
        v >>= 7;
        bytes.push(if v == 0 { byte } else { byte | 0x80 });
        if v == 0 {
            break;
        }
    }
    let mut reader = Reader::new(&bytes);
    assert_eq!(
        reader.next(),
        Some(Err(ProtoError::LengthLimitExceeded)),
        "declared length above the cap must be rejected before slicing"
    );
}

#[test]
fn nesting_above_the_depth_limit_is_rejected() {
    let bytes = [0u8; 8];
    let mut reader = Reader::new(&bytes);
    for depth in 1..=MAX_NESTING_DEPTH {
        reader = reader
            .enter(&bytes)
            .unwrap_or_else(|_| panic!("depth {depth} is within the limit"));
        assert_eq!(reader.depth(), depth, "depth counter");
    }
    assert!(
        matches!(reader.enter(&bytes), Err(ProtoError::DepthLimitExceeded)),
        "one level past the limit must be refused"
    );
}

#[test]
fn truncations_of_a_valid_message_never_panic() {
    let mut writer = Writer::new();
    writer.put_varint(1, 300);
    writer.put_string(2, "hello world");
    let mut child = Writer::new();
    child.put_bytes(1, &[0u8; 40]);
    writer.put_message(3, &child);
    writer.put_float(4, 1.0);
    let bytes = writer.into_bytes();
    for cut in 0..bytes.len() {
        let reader = Reader::new(&bytes[..cut]);
        for _item in reader {}
    }
}

#[test]
fn pseudo_random_bytes_never_panic_the_reader() {
    let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
    for _ in 0..256 {
        let mut bytes = Vec::new();
        for _ in 0..48 {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            bytes.push((state >> 33) as u8);
        }
        let reader = Reader::new(&bytes);
        for item in reader {
            if let Ok((_, Value::LengthDelimited(inner))) = item
                && let Ok(mut nested) = Reader::new(&bytes).enter(inner)
            {
                for _deeper in nested.by_ref() {}
            }
        }
    }
}

#[test]
fn writer_of_empty_message_is_empty() {
    assert!(Writer::new().into_bytes().is_empty());
    assert_eq!(Reader::new(&[]).next(), None);
}

#[test]
fn varints_beyond_one_byte_stay_canonical() {
    // 300 = 0b10_0101100 → [0xAC, 0x02]
    let mut writer = Writer::new();
    writer.put_varint(1, 300);
    assert_eq!(writer.as_slice(), &[0x08, 0xAC, 0x02]);
    let mut reader = Reader::new(&[0x08, 0xAC, 0x02]);
    assert!(matches!(reader.next(), Some(Ok((1, Value::Varint(300))))));
}
