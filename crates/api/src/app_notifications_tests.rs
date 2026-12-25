//! Unit tests of the notification cursor.

use time::OffsetDateTime;

use super::{decode_cursor, encode_cursor};

#[test]
fn a_cursor_keeps_the_moment_to_the_microsecond() {
    let at = OffsetDateTime::from_unix_timestamp_nanos(1_798_000_000_123_456_000)
        .expect("a valid moment");
    assert_eq!(decode_cursor(&encode_cursor(at)), Some(at));
}

#[test]
fn other_text_is_no_cursor() {
    for raw in [
        "",
        "x",
        "1.5",
        "99999999999999999999",
        "9223372036854775807",
    ] {
        assert_eq!(decode_cursor(raw), None, "{raw:?}");
    }
}
