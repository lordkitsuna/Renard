//! Playback reports for signed-in viewers (yt-watch-reports).
//!
//! YouTube's own page reports what its player does: one
//! `/api/stats/playback` when playback starts and `/api/stats/watchtime`
//! while watching (capture 2026-12-27, `docs/inventory/sabr-wire.md`). An
//! account that streams for hours without a single report does not look
//! like a person watching, so Renard sends the same two reports for a
//! viewer who watches signed in. The player tells the server what it does
//! (play, pause, seek, a tick while playing, the end); this module keeps
//! the per-(viewer, video) state and says which report is due with which
//! parameters. Sending is the caller's job.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use model::streams::WatchReportUrls;
use uuid::Uuid;

/// How long an offered video waits for its player's next event; a long
/// pause keeps its place (fix-pause-resume) and its reports.
pub const IDLE: Duration = Duration::from_secs(6 * 60 * 60);
/// The most videos kept at once; the one idle longest goes first.
pub const MAX_ENTRIES: usize = 512;
/// The page's first watch-time reports, in seconds since play started.
const FIRST_REPORTS: [f64; 4] = [10.0, 20.0, 30.0, 54.0];
/// After those, the page reports every 40 s.
const LATER_EVERY: f64 = 40.0;
/// A pause or resume sooner than this after the last report is folded
/// into the next one instead of sending another.
const MIN_GAP: f64 = 2.0;

/// What the player reports.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PlayerEvent {
    /// Playback started or resumed.
    Play,
    /// Paused.
    Pause,
    /// Jumped from `from` to the event's position.
    Seek {
        /// The position before the jump, in seconds.
        from: f64,
    },
    /// Still playing (the player's periodic tick).
    Tick,
    /// Played to the end, or the viewer left the page.
    End,
}

/// One player event with the player's state at that moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EventInput {
    /// What happened.
    pub event: PlayerEvent,
    /// The playing position in seconds.
    pub position: f64,
    /// The volume, 0 to 100.
    pub volume: u8,
    /// Whether the player is muted.
    pub muted: bool,
}

/// Which of the two report URLs a report goes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReportKind {
    /// `/api/stats/playback`, once when playback starts.
    Playback,
    /// `/api/stats/watchtime`.
    Watchtime,
}

/// A report that is due: the URL to send it to, with its parameters.
#[derive(Clone, PartialEq, Eq)]
pub struct DueReport {
    /// Which report it is.
    pub kind: ReportKind,
    /// The full URL. Carries signed ids: never log it.
    pub url: String,
}

impl std::fmt::Debug for DueReport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DueReport")
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

/// The reports of one viewer's videos.
#[derive(Default)]
pub struct WatchReports {
    entries: Mutex<HashMap<(Uuid, String), Watch>>,
}

impl std::fmt::Debug for WatchReports {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Counts only: the URLs are secrets.
        let count = self
            .entries
            .lock()
            .map(|entries| entries.len())
            .unwrap_or(0);
        f.debug_struct("WatchReports")
            .field("videos", &count)
            .finish()
    }
}

impl WatchReports {
    /// Keeps `urls` for `user` watching `video_id`, from a signed-in fetch.
    /// A video already playing keeps its state (a manifest asked again);
    /// only its URLs are renewed.
    pub fn offer(&self, user: Uuid, video_id: &str, urls: WatchReportUrls, now: Instant) {
        let mut entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        entries.retain(|_, watch| now.saturating_duration_since(watch.touched) < IDLE);
        let key = (user, video_id.to_owned());
        if let Some(watch) = entries.get_mut(&key) {
            watch.urls = urls;
            watch.touched = now;
            return;
        }
        if entries.len() >= MAX_ENTRIES
            && let Some(oldest) = entries
                .iter()
                .min_by_key(|(_, watch)| watch.touched)
                .map(|(key, _)| key.clone())
        {
            entries.remove(&oldest);
        }
        entries.insert(key, Watch::new(urls.clone(), urls.cpn, now));
    }

    /// Applies one player event; the reports now due, in sending order.
    /// Nothing for a video that was not offered (a guest stream).
    pub fn on_event(
        &self,
        user: Uuid,
        video_id: &str,
        input: EventInput,
        now: Instant,
    ) -> Vec<DueReport> {
        let mut entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        let Some(watch) = entries.get_mut(&(user, video_id.to_owned())) else {
            return Vec::new();
        };
        watch.touched = now;
        watch.on_event(input, now)
    }
}

/// One offered video.
struct Watch {
    urls: WatchReportUrls,
    cpn: String,
    touched: Instant,
    play: Option<Play>,
}

/// A range played, in seconds of the video.
struct Played {
    start: f64,
    end: f64,
}

impl Played {
    /// From `start` to `end`, never backwards.
    fn new(start: f64, end: f64) -> Self {
        Self {
            start,
            end: end.max(start),
        }
    }
}

/// A started playback.
struct Play {
    started: Instant,
    /// Index into [`FIRST_REPORTS`]; past its end, every [`LATER_EVERY`].
    scheduled: usize,
    /// When the next scheduled report is due, in `rt` seconds.
    next_rt: f64,
    /// Played ranges not reported yet.
    ranges: Vec<Played>,
    /// Where the range being played now began; `None` while paused.
    open: Option<f64>,
    /// The `rt` of the last report sent.
    last_report: f64,
    /// The `rt` of the viewer's last own action (play, pause, seek).
    last_action: f64,
}

impl Watch {
    fn new(urls: WatchReportUrls, cpn: String, now: Instant) -> Self {
        Self {
            urls,
            cpn,
            touched: now,
            play: None,
        }
    }

    fn on_event(&mut self, input: EventInput, now: Instant) -> Vec<DueReport> {
        let position = clean_position(input.position);
        let Some(play) = self.play.as_mut() else {
            if input.event != PlayerEvent::Play {
                return Vec::new();
            }
            let play = Play {
                started: now,
                scheduled: 0,
                next_rt: FIRST_REPORTS[0],
                ranges: Vec::new(),
                open: Some(position),
                last_report: 0.0,
                last_action: 0.0,
            };
            let report = self.playback_report(&play, &input, position);
            self.play = Some(play);
            return vec![report];
        };
        let rt = now.saturating_duration_since(play.started).as_secs_f64();
        match input.event {
            PlayerEvent::Play => {
                play.last_action = rt;
                if play.open.is_some() {
                    return Vec::new();
                }
                play.open = Some(position);
                if rt - play.last_report < MIN_GAP {
                    return Vec::new();
                }
                let report = watchtime(
                    &self.urls,
                    &self.cpn,
                    play,
                    &input,
                    position,
                    rt,
                    Flow::Resumed,
                );
                vec![report]
            }
            PlayerEvent::Pause | PlayerEvent::End => {
                play.last_action = rt;
                let ended = input.event == PlayerEvent::End;
                let Some(start) = play.open.take() else {
                    return Vec::new();
                };
                play.ranges.push(Played::new(start, position));
                if !ended && rt - play.last_report < MIN_GAP {
                    return Vec::new();
                }
                let flow = if ended { Flow::Ended } else { Flow::Paused };
                let report = watchtime(&self.urls, &self.cpn, play, &input, position, rt, flow);
                if ended {
                    self.play = None;
                }
                vec![report]
            }
            PlayerEvent::Seek { from } => {
                play.last_action = rt;
                if let Some(start) = play.open {
                    let from = clean_position(from);
                    play.ranges.push(Played::new(start, from));
                    play.open = Some(position);
                }
                Vec::new()
            }
            PlayerEvent::Tick => {
                if play.open.is_none() || rt < play.next_rt {
                    return Vec::new();
                }
                let report = watchtime(
                    &self.urls,
                    &self.cpn,
                    play,
                    &input,
                    position,
                    rt,
                    Flow::Scheduled,
                );
                vec![report]
            }
        }
    }

    fn playback_report(&self, play: &Play, input: &EventInput, position: f64) -> DueReport {
        let params = vec![
            ("ns", "yt".to_owned()),
            ("el", "detailpage".to_owned()),
            ("cpn", self.cpn.clone()),
            ("ver", "2".to_owned()),
            ("cmt", seconds(position)),
            ("fs", "0".to_owned()),
            ("rt", "0".to_owned()),
            ("lact", "0".to_owned()),
            ("volume", input.volume.min(100).to_string()),
            ("muted", u8::from(input.muted).to_string()),
            ("rtn", seconds(play.next_rt)),
        ];
        DueReport {
            kind: ReportKind::Playback,
            url: with_params(&self.urls.playback, &params),
        }
    }
}

/// Why a watch-time report goes out.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Flow {
    Scheduled,
    Paused,
    Resumed,
    Ended,
}

fn watchtime(
    urls: &WatchReportUrls,
    cpn: &str,
    play: &mut Play,
    input: &EventInput,
    position: f64,
    rt: f64,
    flow: Flow,
) -> DueReport {
    // The range played up to now; a playing range goes on from here.
    if let Some(start) = play.open {
        play.ranges.push(Played::new(start, position));
        play.open = Some(position);
    }
    if play.ranges.is_empty() {
        play.ranges.push(Played::new(position, position));
    }
    let starts: Vec<String> = play
        .ranges
        .iter()
        .map(|range| seconds(range.start))
        .collect();
    let ends: Vec<String> = play.ranges.iter().map(|range| seconds(range.end)).collect();
    play.ranges.clear();
    let playing = matches!(flow, Flow::Scheduled | Flow::Resumed);
    if flow == Flow::Scheduled {
        play.scheduled += 1;
    }
    play.next_rt = match FIRST_REPORTS.get(play.scheduled) {
        Some(at) if flow == Flow::Scheduled => (*at).max(rt + MIN_GAP),
        _ => rt + LATER_EVERY,
    };
    let lact_ms = ((rt - play.last_action).max(0.0) * 1000.0).round();
    let mut params = vec![
        ("ns", "yt".to_owned()),
        ("el", "detailpage".to_owned()),
        ("cpn", cpn.to_owned()),
        ("ver", "2".to_owned()),
        ("cmt", seconds(position)),
        ("fs", "0".to_owned()),
        ("rt", seconds(rt)),
        ("lact", format!("{lact_ms:.0}")),
        (
            "state",
            if playing { "playing" } else { "paused" }.to_owned(),
        ),
        ("volume", input.volume.min(100).to_string()),
        ("muted", u8::from(input.muted).to_string()),
    ];
    if flow == Flow::Ended {
        params.push(("final", "1".to_owned()));
    }
    if playing {
        params.push(("rtn", seconds(play.next_rt)));
    }
    if flow == Flow::Scheduled {
        params.push(("rti", format!("{:.0}", rt.floor())));
    }
    params.push(("st", starts.join(",")));
    params.push(("et", ends.join(",")));
    play.last_report = rt;
    DueReport {
        kind: ReportKind::Watchtime,
        url: with_params(&urls.watchtime, &params),
    }
}

/// A position as the player gives it, made safe: never negative, never
/// NaN or infinite.
fn clean_position(position: f64) -> f64 {
    if position.is_finite() {
        position.max(0.0)
    } else {
        0.0
    }
}

/// Seconds with at most three decimals and no trailing zeros
/// (`12.3`, `5.264`, `9`), as the page writes them.
fn seconds(value: f64) -> String {
    let text = format!("{:.3}", clean_position(value));
    let text = text.trim_end_matches('0').trim_end_matches('.');
    text.to_owned()
}

/// `base` with `params` added; a parameter the base URL already carries
/// keeps the base's value.
fn with_params(base: &str, params: &[(&str, String)]) -> String {
    let Ok(mut url) = url::Url::parse(base) else {
        return base.to_owned();
    };
    let present: Vec<String> = url
        .query_pairs()
        .map(|(name, _)| name.into_owned())
        .collect();
    {
        let mut query = url.query_pairs_mut();
        for (name, value) in params {
            if !present.iter().any(|have| have == name) {
                query.append_pair(name, value);
            }
        }
    }
    url.into()
}

#[cfg(test)]
#[path = "watch_reports_tests.rs"]
mod watch_reports_tests;
