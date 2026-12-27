//! Tests for the background playability check (lib-2): the rate split, and
//! one round against the test database.

use std::collections::HashMap;

use db::{FeedItemRow, ItemFlags, TestDb};

use super::{check_once, per_round, round_secs};
use crate::feed_refresh_tests::stub;

#[test]
fn the_hourly_rate_splits_into_rounds() {
    assert_eq!(per_round(120), 2);
    assert_eq!(per_round(60), 1);
    assert_eq!(per_round(61), 2);
    assert_eq!(per_round(0), 1, "at least one per round when enabled");
}

/// fix-check-rate: below 60 an hour the rounds are spread out, so the
/// hourly total never exceeds the setting.
#[test]
fn a_low_rate_spreads_its_rounds_out() {
    assert_eq!(round_secs(120), 60);
    assert_eq!(round_secs(60), 60);
    assert_eq!(round_secs(30), 120);
    assert_eq!(
        round_secs(7),
        515,
        "7 an hour: one every 515 s (6.99 an hour)"
    );
    assert_eq!(round_secs(1), 3600);
    for rate in 1..=200_u32 {
        let per_hour = 3600 / round_secs(rate) * per_round(rate) as u64;
        assert!(
            per_hour <= u64::from(rate.max(60)) + 59,
            "rate {rate}: {per_hour}"
        );
        if rate < 60 {
            assert!(per_hour <= u64::from(rate), "rate {rate}: {per_hour}");
        }
    }
}

fn row(id: &str, uploaded_ms: i64) -> FeedItemRow {
    FeedItemRow {
        video_id: id.to_owned(),
        uploaded_ms,
        payload: serde_json::json!({ "url": format!("/watch?v={id}") }),
    }
}

#[tokio::test]
#[ignore = "requires test database"]
async fn a_round_checks_unknown_published_videos_once() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let far_future = i64::MAX / 2;
    db.upsert_feed_items(
        "UCtest",
        &[
            row("aaaaaaaaaaa", 3000),
            row("bbbbbbbbbbb", 2000),
            row("ccccccccccc", 1000),
            row("upcoming111", far_future),
        ],
    )
    .await
    .expect("the items store");
    let known = ItemFlags {
        members_only: Some(false),
        age_restricted: Some(false),
    };
    db.record_item_flags("youtube", "bbbbbbbbbbb", known)
        .await
        .expect("recorded");

    let extractor = stub(&[], false);
    let mut attempted = HashMap::new();
    let first = check_once(db, &extractor, 1, &mut attempted).await;
    assert_eq!(first.len(), 1, "the budget is kept: {first:?}");
    let second = check_once(db, &extractor, 5, &mut attempted).await;
    let mut all: Vec<String> = first.into_iter().chain(second).collect();
    all.sort();
    assert_eq!(
        all,
        ["aaaaaaaaaaa", "ccccccccccc"],
        "known and upcoming videos are skipped"
    );
    let third = check_once(db, &extractor, 5, &mut attempted).await;
    assert!(
        third.is_empty(),
        "a check that taught nothing waits before retrying: {third:?}"
    );
    let calls = extractor
        .streams_calls
        .lock()
        .expect("the lock is not poisoned")
        .clone();
    assert_eq!(calls.len(), 2, "{calls:?}");
    test_db.drop_schema().await;
}
