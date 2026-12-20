//! Unit tests of the watch history page body.

use api::HistoryRow;
use time::Duration;
use time::macros::datetime;

use crate::format::time_ago;
use crate::history_page::{HistoryPage, PAGE_SIZE, Recording, history_body};

fn row(id: &str, position: i64, duration: Option<i64>) -> HistoryRow {
    HistoryRow {
        service: "youtube".to_string(),
        video_id: id.to_string(),
        title: Some(format!("Title {id}")),
        uploader_name: Some("Blender".to_string()),
        uploader_url: Some("/channel/UCSMOQeBJ2RAnuFungnQOxLg".to_string()),
        thumbnail_url: None,
        duration,
        position_seconds: position,
        watched_at: datetime!(2026-12-20 10:00 UTC),
    }
}

#[test]
fn watched_ago_reads_like_a_person() {
    let now = datetime!(2026-12-20 12:00 UTC);
    assert_eq!(time_ago(now - Duration::seconds(20), now), "just now");
    assert_eq!(time_ago(now - Duration::minutes(1), now), "1 minute ago");
    assert_eq!(time_ago(now - Duration::hours(3), now), "3 hours ago");
    assert_eq!(time_ago(now - Duration::days(2), now), "2 days ago");
    assert_eq!(
        time_ago(datetime!(2026-10-25 08:00 UTC), now),
        "Oct 25, 2026",
        "older than a week shows the date"
    );
}

#[test]
fn history_lists_watches_with_progress_and_remove_forms() {
    let rows = [
        row("aqz-KE-bpKQ", 95, Some(635)),
        row("WhWc3b3KhnY", 630, Some(635)),
    ];
    let html = history_body(
        &rows,
        Recording::On,
        "tok",
        HistoryPage::First,
        datetime!(2026-12-20 12:00 UTC),
    )
    .into_string();
    assert!(
        html.contains("/ui/watch?v=aqz-KE-bpKQ"),
        "the watch link: {html}"
    );
    assert!(
        html.contains("Watched 2 hours ago · stopped at 1:35 of 10:35"),
        "{html}"
    );
    assert!(
        html.contains("· finished"),
        "a watch near the end is finished: {html}"
    );
    assert!(
        html.contains("/ui/channel/UCSMOQeBJ2RAnuFungnQOxLg"),
        "the channel link is local: {html}"
    );
    assert!(
        html.contains("i.ytimg.com") || html.contains("/proxy/"),
        "a missing thumbnail falls back to YouTube's: {html}"
    );
    assert_eq!(
        html.matches("action=\"/ui/history/remove\"").count(),
        2,
        "one remove form per watch: {html}"
    );
    assert!(html.contains("Pause history"), "{html}");
    assert!(html.contains("Clear history"), "{html}");
    assert!(
        !html.contains("Older"),
        "no paging under a full page: {html}"
    );
}

#[test]
fn history_offers_older_after_a_full_page() {
    let rows: Vec<HistoryRow> = (0..PAGE_SIZE)
        .map(|_| row("aqz-KE-bpKQ", 1, None))
        .collect();
    let html = history_body(
        &rows,
        Recording::On,
        "tok",
        HistoryPage::First,
        datetime!(2026-12-20 12:00 UTC),
    )
    .into_string();
    assert!(
        html.contains("/ui/history?before="),
        "the older link: {html}"
    );
}

#[test]
fn paused_and_empty_history_say_so() {
    let html = history_body(
        &[],
        Recording::Paused,
        "tok",
        HistoryPage::First,
        datetime!(2026-12-20 12:00 UTC),
    )
    .into_string();
    assert!(html.contains("History is paused"), "{html}");
    assert!(html.contains("Resume history"), "{html}");
    assert!(html.contains("Nothing here yet"), "{html}");
    assert!(!html.contains("Clear history"), "nothing to clear: {html}");
}
