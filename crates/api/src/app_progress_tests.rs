use serde_json::json;
use time::OffsetDateTime;

use super::{MAX_ENTRIES, parse};

fn now() -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(1_800_000_000).expect("a valid time")
}

fn entry(id: &str, position: i64, watched_at: i64) -> serde_json::Value {
    json!({ "videoId": id, "position": position, "watchedAt": watched_at })
}

fn body(entries: &[serde_json::Value]) -> Vec<u8> {
    json!({ "entries": entries }).to_string().into_bytes()
}

fn on(service: &str, id: &str) -> serde_json::Value {
    json!({ "service": service, "videoId": id, "position": 5, "watchedAt": 0 })
}

#[test]
fn a_time_in_the_future_counts_as_now() {
    let past = 1_700_000_000_000;
    let future = 1_900_000_000_000;
    let entries = [
        entry("dQw4w9WgXcQ", 5, past),
        entry("9bBRJM7ZaaU", 6, future),
    ];
    let parsed = parse(&body(&entries), now()).expect("a valid report");
    assert_eq!(parsed[0].at.unix_timestamp(), past / 1000);
    assert_eq!(parsed[1].at, now());
}

#[test]
fn bad_reports_are_refused() {
    let good = entry("dQw4w9WgXcQ", 5, 0);
    let too_many = vec![good.clone(); MAX_ENTRIES + 1];
    assert!(parse(&body(&too_many[1..]), now()).is_ok());
    let bad = [
        b"{}".to_vec(),
        body(&too_many),
        body(&[good, entry("short", 5, 0)]),
        body(&[entry("dQw4w9WgXcQ", -1, 0)]),
        body(&[on("twitch", "dQw4w9WgXcQ")]),
        body(&[on("youtube", "2233445566")]),
        body(&[on("elsewhere", "2233445566")]),
        body(&[entry("dQw4w9WgXcQ", 1, i64::MAX)]),
    ];
    for report in bad {
        let text = String::from_utf8_lossy(&report).into_owned();
        assert!(parse(&report, now()).is_err(), "{text}");
    }
}

#[test]
fn each_service_has_its_own_ids() {
    let entries = [on("twitch", "2233445566"), entry("dQw4w9WgXcQ", 5, 0)];
    let parsed = parse(&body(&entries), now()).expect("a valid report");
    let stored: Vec<_> = parsed
        .iter()
        .map(|entry| entry.target.stored_as())
        .collect();
    assert_eq!(
        stored,
        [("twitch", "2233445566"), ("youtube", "dQw4w9WgXcQ")]
    );
}
