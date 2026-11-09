//! Pure unit tests for the watch history request validation.

use super::*;
use db::clamp_position;

#[test]
fn parse_limit_uses_default_and_caps() {
    assert_eq!(parse_limit(None).unwrap(), DEFAULT_HISTORY_LIMIT);
    assert_eq!(parse_limit(Some(1)).unwrap(), 1);
    assert_eq!(
        parse_limit(Some(MAX_HISTORY_LIMIT)).unwrap(),
        MAX_HISTORY_LIMIT
    );
    assert!(parse_limit(Some(0)).is_err(), "zero is rejected");
    assert!(parse_limit(Some(-3)).is_err(), "negative is rejected");
    assert!(
        parse_limit(Some(MAX_HISTORY_LIMIT + 1)).is_err(),
        "over the cap is rejected"
    );
}

#[test]
fn parse_before_converts_millis_and_rejects_bad() {
    assert!(parse_before(None).unwrap().is_none());
    let epoch = parse_before(Some(0)).unwrap().unwrap();
    assert_eq!(epoch.unix_timestamp_nanos(), 0);
    let moment = parse_before(Some(1_700_000_000_000)).unwrap().unwrap();
    assert_eq!(moment.unix_timestamp_nanos(), 1_700_000_000_000 * 1_000_000);
    assert!(parse_before(Some(-1)).is_err(), "negative is rejected");
    // Far past i64 range of nanos: saturates instead of overflowing.
    assert!(parse_before(Some(i64::MAX)).is_ok());
}

#[test]
fn record_fields_validate_body() {
    let body = RecordWatchRequest {
        video_id: "aBcDeFgHiJk".to_string(),
        position: 10,
        duration: Some(100),
    };
    let (video_id, position, duration) = record_fields(&body).unwrap();
    assert_eq!(video_id.as_str(), "aBcDeFgHiJk");
    assert_eq!(position, 10);
    assert_eq!(duration, Some(100));

    let bad_id = RecordWatchRequest {
        video_id: "x".to_string(),
        position: 10,
        duration: None,
    };
    assert!(record_fields(&bad_id).is_err(), "short id is rejected");

    let negative = RecordWatchRequest {
        video_id: "aBcDeFgHiJk".to_string(),
        position: -1,
        duration: None,
    };
    assert!(
        record_fields(&negative).is_err(),
        "negative position is rejected"
    );

    let negative_duration = RecordWatchRequest {
        video_id: "aBcDeFgHiJk".to_string(),
        position: 0,
        duration: Some(-1),
    };
    assert!(
        record_fields(&negative_duration).is_err(),
        "negative duration is rejected"
    );
}

#[test]
fn record_position_clamps() {
    assert_eq!(clamp_position(10, None), 10);
    assert_eq!(clamp_position(-5, None), 0);
    assert_eq!(clamp_position(500, Some(100)), 100);
    assert_eq!(clamp_position(50, Some(100)), 50);
    assert_eq!(clamp_position(0, Some(0)), 0);
}
