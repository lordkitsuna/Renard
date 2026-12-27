use std::time::{Duration, Instant};

use model::streams::WatchReportUrls;
use uuid::Uuid;

use super::{EventInput, PlayerEvent, ReportKind, WatchReports};

const VIDEO: &str = "dQw4w9WgXcQ";

fn urls() -> WatchReportUrls {
    WatchReportUrls {
        playback: "https://s.youtube.com/api/stats/playback?docid=dQw4w9WgXcQ&ei=E&len=212.1"
            .to_owned(),
        watchtime: "https://s.youtube.com/api/stats/watchtime?docid=dQw4w9WgXcQ&ei=E&len=212.1"
            .to_owned(),
        cpn: "CPN-0123456789ab".to_owned(),
    }
}

fn input(event: PlayerEvent, position: f64) -> EventInput {
    EventInput {
        event,
        position,
        volume: 55,
        muted: false,
    }
}

/// The query parameters of a report URL, in order.
fn params(url: &str) -> Vec<(String, String)> {
    url::Url::parse(url)
        .expect("a URL")
        .query_pairs()
        .map(|(name, value)| (name.into_owned(), value.into_owned()))
        .collect()
}

fn param(url: &str, name: &str) -> Option<String> {
    params(url)
        .into_iter()
        .find(|(have, _)| have == name)
        .map(|(_, value)| value)
}

/// Plays from 0 with a tick every second up to `until` seconds; the
/// watch-time reports' `rt` values.
fn tick_until(reports: &WatchReports, user: Uuid, start: Instant, until: u64) -> Vec<String> {
    let mut sent = Vec::new();
    for second in 1..=until {
        let now = start + Duration::from_secs(second);
        for report in reports.on_event(user, VIDEO, input(PlayerEvent::Tick, second as f64), now) {
            assert_eq!(report.kind, ReportKind::Watchtime);
            sent.push(param(&report.url, "rt").expect("rt"));
        }
    }
    sent
}

/// A video that was never offered (a guest stream) sends nothing.
#[test]
fn a_guest_stream_reports_nothing() {
    let reports = WatchReports::default();
    let now = Instant::now();
    let due = reports.on_event(Uuid::new_v4(), VIDEO, input(PlayerEvent::Play, 0.0), now);
    assert!(due.is_empty(), "a guest stream sends nothing: {due:?}");
}

/// The first play sends the playback report once, with the base URL's
/// own values kept and the page's parameters added.
#[test]
fn the_first_play_sends_the_playback_report() {
    let reports = WatchReports::default();
    let user = Uuid::new_v4();
    let now = Instant::now();
    reports.offer(user, VIDEO, urls(), now);
    let due = reports.on_event(user, VIDEO, input(PlayerEvent::Play, 0.0), now);
    assert_eq!(due.len(), 1);
    assert_eq!(due[0].kind, ReportKind::Playback);
    let url = &due[0].url;
    assert!(
        url.starts_with("https://s.youtube.com/api/stats/playback?docid=dQw4w9WgXcQ&ei=E"),
        "the base URL comes first, unchanged"
    );
    assert_eq!(param(url, "len").as_deref(), Some("212.1"));
    assert_eq!(param(url, "ver").as_deref(), Some("2"));
    assert_eq!(param(url, "el").as_deref(), Some("detailpage"));
    assert_eq!(param(url, "volume").as_deref(), Some("55"));
    // The answer's nonce, which its SABR session uses too.
    assert_eq!(param(url, "cpn").as_deref(), Some("CPN-0123456789ab"));
    // A second play while playing sends nothing more.
    let again = reports.on_event(user, VIDEO, input(PlayerEvent::Play, 1.0), now);
    assert!(again.is_empty(), "a play while playing: {again:?}");
}

/// Watch time goes out on the page's schedule: 10, 20, 30, 54, then
/// every 40 s (capture 2026-12-27).
#[test]
fn watch_time_follows_the_page_schedule() {
    let reports = WatchReports::default();
    let user = Uuid::new_v4();
    let start = Instant::now();
    reports.offer(user, VIDEO, urls(), start);
    reports.on_event(user, VIDEO, input(PlayerEvent::Play, 0.0), start);
    let sent = tick_until(&reports, user, start, 140);
    assert_eq!(sent, ["10", "20", "30", "54", "94", "134"]);
}

/// Each report names the range played since the last one, and the next
/// report's time.
#[test]
fn a_report_carries_the_played_range() {
    let reports = WatchReports::default();
    let user = Uuid::new_v4();
    let start = Instant::now();
    reports.offer(user, VIDEO, urls(), start);
    reports.on_event(user, VIDEO, input(PlayerEvent::Play, 0.0), start);
    let mut last = None;
    for second in 1..=20 {
        let now = start + Duration::from_secs(second);
        if let Some(report) = reports
            .on_event(user, VIDEO, input(PlayerEvent::Tick, second as f64), now)
            .pop()
        {
            last = Some(report);
        }
    }
    let url = last.expect("a report").url;
    assert_eq!(param(&url, "st").as_deref(), Some("10"));
    assert_eq!(param(&url, "et").as_deref(), Some("20"));
    assert_eq!(param(&url, "state").as_deref(), Some("playing"));
    assert_eq!(param(&url, "rtn").as_deref(), Some("30"));
    assert_eq!(param(&url, "rti").as_deref(), Some("20"));
}

/// A pause reports at once as paused; the resume reports at once as
/// playing with an empty range at the position, as the page does.
#[test]
fn pause_and_resume_report_at_once() {
    let reports = WatchReports::default();
    let user = Uuid::new_v4();
    let start = Instant::now();
    reports.offer(user, VIDEO, urls(), start);
    reports.on_event(user, VIDEO, input(PlayerEvent::Play, 0.0), start);
    let paused = reports.on_event(
        user,
        VIDEO,
        input(PlayerEvent::Pause, 5.5),
        start + Duration::from_secs(5),
    );
    let url = &paused[0].url;
    assert_eq!(param(url, "state").as_deref(), Some("paused"));
    assert_eq!(param(url, "st").as_deref(), Some("0"));
    assert_eq!(param(url, "et").as_deref(), Some("5.5"));
    assert_eq!(param(url, "rtn"), None, "a paused report names no next one");
    // A long pause: nothing is due while paused.
    let ticks = reports.on_event(
        user,
        VIDEO,
        input(PlayerEvent::Tick, 5.5),
        start + Duration::from_secs(600),
    );
    assert!(ticks.is_empty(), "nothing is due while paused: {ticks:?}");
    let resumed = reports.on_event(
        user,
        VIDEO,
        input(PlayerEvent::Play, 5.5),
        start + Duration::from_secs(900),
    );
    let url = &resumed[0].url;
    assert_eq!(param(url, "state").as_deref(), Some("playing"));
    assert_eq!(param(url, "st").as_deref(), Some("5.5"));
    assert_eq!(param(url, "et").as_deref(), Some("5.5"));
    assert_eq!(param(url, "rtn").as_deref(), Some("940"));
}

/// A seek closes the range at the old position and opens one at the new;
/// the next report lists both, comma-separated.
#[test]
fn a_seek_splits_the_ranges() {
    let reports = WatchReports::default();
    let user = Uuid::new_v4();
    let start = Instant::now();
    reports.offer(user, VIDEO, urls(), start);
    reports.on_event(user, VIDEO, input(PlayerEvent::Play, 0.0), start);
    reports.on_event(
        user,
        VIDEO,
        input(PlayerEvent::Seek { from: 4.0 }, 100.0),
        start + Duration::from_secs(4),
    );
    let due = reports.on_event(
        user,
        VIDEO,
        input(PlayerEvent::Tick, 106.0),
        start + Duration::from_secs(10),
    );
    let url = &due[0].url;
    assert_eq!(param(url, "st").as_deref(), Some("0,100"));
    assert_eq!(param(url, "et").as_deref(), Some("4,106"));
}

/// The end sends a final report, and a replay starts with a new playback
/// report.
#[test]
fn the_end_is_final() {
    let reports = WatchReports::default();
    let user = Uuid::new_v4();
    let start = Instant::now();
    reports.offer(user, VIDEO, urls(), start);
    reports.on_event(user, VIDEO, input(PlayerEvent::Play, 0.0), start);
    let end = reports.on_event(
        user,
        VIDEO,
        input(PlayerEvent::End, 212.0),
        start + Duration::from_secs(1),
    );
    assert_eq!(param(&end[0].url, "final").as_deref(), Some("1"));
    let replay = reports.on_event(
        user,
        VIDEO,
        input(PlayerEvent::Play, 0.0),
        start + Duration::from_secs(2),
    );
    assert_eq!(replay[0].kind, ReportKind::Playback);
}

/// Reports belong to their viewer: another user's events change nothing.
#[test]
fn another_viewer_cannot_report_for_someone() {
    let reports = WatchReports::default();
    let user = Uuid::new_v4();
    let now = Instant::now();
    reports.offer(user, VIDEO, urls(), now);
    let other = reports.on_event(Uuid::new_v4(), VIDEO, input(PlayerEvent::Play, 0.0), now);
    assert!(other.is_empty(), "another viewer's event: {other:?}");
}

/// Bad player values never reach the URL as NaN or negative numbers.
#[test]
fn bad_positions_are_cleaned() {
    let reports = WatchReports::default();
    let user = Uuid::new_v4();
    let now = Instant::now();
    reports.offer(user, VIDEO, urls(), now);
    let due = reports.on_event(user, VIDEO, input(PlayerEvent::Play, f64::NAN), now);
    assert_eq!(param(&due[0].url, "cmt").as_deref(), Some("0"));
    let debug = format!("{:?}", due[0]);
    assert!(
        !debug.contains("youtube.com"),
        "Debug never shows the URL: {debug}"
    );
}
