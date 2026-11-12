//! Unit tests of the duration and count formatters.

use crate::format::{format_count, format_duration};

#[test]
fn format_duration_short_and_long() {
    assert_eq!(format_duration(0), "0:00");
    assert_eq!(format_duration(45), "0:45");
    assert_eq!(format_duration(65), "1:05");
    assert_eq!(format_duration(3661), "1:01:01");
    assert_eq!(format_duration(2 * 3600 + 3 * 60 + 4), "2:03:04");
}

#[test]
fn format_count_compact() {
    assert_eq!(format_count(0), "0");
    assert_eq!(format_count(999), "999");
    assert_eq!(format_count(1_000), "1.0K");
    assert_eq!(format_count(1_234), "1.2K");
    assert_eq!(format_count(1_234_567), "1.2M");
    assert_eq!(format_count(3_400_000), "3.4M");
}
