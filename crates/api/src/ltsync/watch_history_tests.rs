//! Unit tests for the v1 watch-history mappings, the state validation and
//! the list window.

use super::{
    LtChannel, LtCreateVideo, LtWatchEntry, LtWatchHistoryItem, MAX_ADDED_DATE_MS, entry_to_watch,
    page_window, valid_added_date, valid_watched_state, watch_to_entry,
};

/// The metadata of the entry helpers.
fn item(state: &str, added_date: i64, position_millis: Option<i64>) -> LtWatchHistoryItem {
    LtWatchHistoryItem {
        added_date,
        watched_state: state.to_owned(),
        position_millis,
    }
}

/// A v1 video with every field set, for the mapping tests.
fn video(id: &str, duration: i64) -> LtCreateVideo {
    LtCreateVideo {
        id: id.to_owned(),
        title: format!("Title of {id}"),
        thumbnail_url: format!("https://example.com/{id}.jpg"),
        duration,
        upload_date: 456,
        uploader: LtChannel {
            id: "UCabcdefghijklmnopqrstuv".to_owned(),
            name: "A channel".to_owned(),
            avatar: Some("https://example.com/avatar.jpg".to_owned()),
            verified: true,
        },
    }
}

/// The full entry of the mapping helpers.
fn full_entry() -> LtWatchEntry {
    LtWatchEntry {
        metadata: Some(item("completed", 1234, Some(5000))),
        video: Some(video("abcdefghijk", 600)),
    }
}

#[test]
fn page_window_defaults() {
    assert_eq!(
        page_window(None, None),
        (0, 20),
        "the defaults are page one"
    );
}

#[test]
fn page_window_page_three() {
    assert_eq!(
        page_window(Some(3), Some(10)),
        (20, 10),
        "page three of ten starts at offset twenty"
    );
}

#[test]
fn page_window_page_zero_and_negative_act_as_one() {
    assert_eq!(
        page_window(Some(0), Some(10)),
        (0, 10),
        "page zero is page one"
    );
    assert_eq!(
        page_window(Some(-7), Some(10)),
        (0, 10),
        "a negative page is page one"
    );
}

#[test]
fn page_window_clamps_page_size() {
    assert_eq!(
        page_window(Some(1), Some(1000)),
        (0, 100),
        "the page size is clamped to one hundred"
    );
    assert_eq!(
        page_window(Some(1), Some(0)),
        (0, 20),
        "a zero page size is the default"
    );
    assert_eq!(
        page_window(Some(1), Some(-3)),
        (0, 20),
        "a negative page size is the default"
    );
}

#[test]
fn page_window_huge_page_does_not_overflow() {
    assert_eq!(
        page_window(Some(i64::MAX), Some(100)),
        (i64::MAX, 100),
        "a huge page saturates the offset instead of overflowing"
    );
    assert_eq!(
        page_window(Some(0), Some(100)),
        (0, 100),
        "page zero starts at offset zero"
    );
    assert_eq!(
        page_window(Some(-7), Some(100)),
        (0, 100),
        "a negative page starts at offset zero"
    );
}

#[test]
fn added_date_limit_accepts_max_rejects_above() {
    assert!(
        valid_added_date(MAX_ADDED_DATE_MS),
        "the maximum instant is accepted"
    );
    assert!(
        !valid_added_date(MAX_ADDED_DATE_MS + 1),
        "one millisecond past the maximum is rejected"
    );
    assert!(!valid_added_date(-1), "a negative value is rejected");
}

#[test]
fn entry_round_trips_through_watch_v1() {
    let entry = full_entry();
    let (metadata, video) = (
        entry.metadata.as_ref().unwrap(),
        entry.video.as_ref().unwrap(),
    );
    let stored = entry_to_watch(metadata, video);
    assert_eq!(
        stored.video_id, "abcdefghijk",
        "the video id is the row key"
    );
    let back = watch_to_entry(&stored);
    assert_eq!(
        back,
        full_entry(),
        "the entry comes back unchanged from the stored form"
    );
}

#[test]
fn negative_duration_maps_to_none_and_back_to_minus_one() {
    let entry = LtWatchEntry {
        video: Some(video("abcdefghijk", -1)),
        ..full_entry()
    };
    let (metadata, video) = (
        entry.metadata.as_ref().unwrap(),
        entry.video.as_ref().unwrap(),
    );
    let stored = entry_to_watch(metadata, video);
    assert_eq!(stored.duration, None, "a negative duration is not stored");
    let back = watch_to_entry(&stored);
    assert_eq!(
        back.video.as_ref().unwrap().duration,
        -1,
        "it comes back as -1"
    );
}

#[test]
fn state_validation_accepts_exactly_the_four_values() {
    for state in ["planned", "watching", "completed", "dropped"] {
        assert!(valid_watched_state(state), "{state} is accepted");
    }
    for state in ["", "watched", "Planned", "COMPLETED", "watching "] {
        assert!(!valid_watched_state(state), "{state:?} is rejected");
    }
}
