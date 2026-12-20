//! Unit tests of the duration and count formatters.

use crate::format::{format_count, format_count_noun, format_duration};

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

#[test]
fn upload_dates_read_like_dates() {
    use crate::format::format_upload_date;
    assert_eq!(format_upload_date("2009-10-25T00:00:00Z"), "Oct 25, 2009");
    assert_eq!(format_upload_date("2026-01-03"), "Jan 3, 2026");
    for kept in [
        "2 years ago",
        "2009-13-01",
        "2009-10-25 later",
        "",
        "Streamed live",
    ] {
        assert_eq!(format_upload_date(kept), kept);
    }
}

#[test]
fn count_noun_is_singular_only_for_one() {
    assert_eq!(format_count_noun(1, "video", "videos"), "1 video");
    assert_eq!(format_count_noun(0, "video", "videos"), "0 videos");
    assert_eq!(format_count_noun(12, "video", "videos"), "12 videos");
    assert_eq!(format_count_noun(1_200, "video", "videos"), "1.2K videos");
}
