//! The manifest's first-answer wait honours YouTube's wait ticket: a
//! session that announced a wait longer than the manifest budget is
//! still waited for (sabr-web-2), one that announced none is not.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use sabr::{FormatDescription, FormatId, FormatKey, StreamError, StreamReadiness, TimelineEntry};

use super::wait_for_timeline;
use crate::sabr_manifest::SABR_MANIFEST_WAIT;
use crate::sabr_serve::SabrSegmentSource;

/// A source that stays unanswered until `answers_at`, optionally having
/// announced a server wait that ends at `wait_until`.
struct TicketSource {
    answers_at: tokio::time::Instant,
    wait_until: Option<tokio::time::Instant>,
}

impl SabrSegmentSource for TicketSource {
    fn get_init(
        &self,
        _format: &FormatId,
    ) -> Pin<Box<dyn Future<Output = Result<Bytes, StreamError>> + Send + '_>> {
        Box::pin(async { Ok(Bytes::from_static(b"INIT")) })
    }

    fn get_segment(
        &self,
        _format: &FormatId,
        _sequence: i64,
    ) -> Pin<Box<dyn Future<Output = Result<Bytes, StreamError>> + Send + '_>> {
        Box::pin(async { Ok(Bytes::from_static(b"SEGMENT")) })
    }

    fn formats(&self) -> Vec<FormatDescription> {
        vec![FormatDescription {
            key: FormatKey {
                itag: 136,
                last_modified: 1,
            },
            xtags: String::new(),
            mime_type: Some("video/mp4; codecs=\"avc1.4d401f\"".to_string()),
            bitrate_bps: Some(1_000_000),
            has_init: true,
            init_segment: Some(Bytes::from_static(b"INIT")),
            timeline: vec![TimelineEntry {
                sequence: 1,
                start_ms: 0,
                duration_ms: 5_000,
                byte_len: Some(7),
            }],
        }]
    }

    fn is_idle(&self, _idle_timeout: Duration, _now: tokio::time::Instant) -> bool {
        false
    }

    fn readiness(&self) -> StreamReadiness {
        if tokio::time::Instant::now() >= self.answers_at {
            StreamReadiness::Answered
        } else {
            StreamReadiness::Pending
        }
    }

    fn server_wait_until(&self) -> Option<tokio::time::Instant> {
        self.wait_until
            .filter(|until| *until > tokio::time::Instant::now())
    }
}

/// The ticket measured live: 24 s, three times the manifest budget.
const TICKET: Duration = Duration::from_secs(24);

#[tokio::test(start_paused = true)]
async fn an_announced_server_wait_is_waited_out() {
    let now = tokio::time::Instant::now();
    let source: Arc<dyn SabrSegmentSource> = Arc::new(TicketSource {
        answers_at: now + TICKET + Duration::from_secs(1),
        wait_until: Some(now + TICKET),
    });
    assert!(TICKET > SABR_MANIFEST_WAIT, "the case this guards");
    let waited = wait_for_timeline(&source).await;
    assert!(
        waited.formats.is_some(),
        "the manifest waits past the announced wait"
    );
    assert_eq!(
        waited.announced_until,
        Some(now + TICKET),
        "the wait is kept for the slow-start note"
    );
}

#[tokio::test(start_paused = true)]
async fn without_a_ticket_the_budget_still_ends_the_wait() {
    let now = tokio::time::Instant::now();
    let source: Arc<dyn SabrSegmentSource> = Arc::new(TicketSource {
        answers_at: now + TICKET + Duration::from_secs(1),
        wait_until: None,
    });
    let started = tokio::time::Instant::now();
    assert!(wait_for_timeline(&source).await.formats.is_none());
    assert!(
        started.elapsed() < TICKET,
        "no announced wait: the manifest gives up at its own budget"
    );
}

/// An answered source whose one format has its init and a single segment
/// of unknown duration (not usable yet), recording the segments asked for.
struct DriveSource {
    asked: std::sync::Mutex<Vec<i64>>,
}

impl SabrSegmentSource for DriveSource {
    fn get_init(
        &self,
        _format: &FormatId,
    ) -> Pin<Box<dyn Future<Output = Result<Bytes, StreamError>> + Send + '_>> {
        Box::pin(async { Ok(Bytes::from_static(b"INIT")) })
    }

    fn get_segment(
        &self,
        _format: &FormatId,
        sequence: i64,
    ) -> Pin<Box<dyn Future<Output = Result<Bytes, StreamError>> + Send + '_>> {
        if let Ok(mut asked) = self.asked.lock() {
            asked.push(sequence);
        }
        Box::pin(async { Ok(Bytes::from_static(b"SEGMENT")) })
    }

    fn formats(&self) -> Vec<FormatDescription> {
        vec![FormatDescription {
            key: FormatKey {
                itag: 136,
                last_modified: 1,
            },
            xtags: String::new(),
            mime_type: Some("video/mp4; codecs=\"avc1.4d401f\"".to_string()),
            bitrate_bps: Some(1_000_000),
            has_init: true,
            init_segment: Some(Bytes::from_static(b"INIT")),
            timeline: vec![TimelineEntry {
                sequence: 1,
                start_ms: 0,
                duration_ms: 0,
                byte_len: None,
            }],
        }]
    }

    fn is_idle(&self, _idle_timeout: Duration, _now: tokio::time::Instant) -> bool {
        false
    }

    fn readiness(&self) -> StreamReadiness {
        StreamReadiness::Answered
    }
}

/// The drive asks for the first segment the timeline lists: media
/// segments are numbered from 1, and segment 0 never arrives.
#[tokio::test(start_paused = true)]
async fn the_drive_asks_for_the_first_listed_segment() {
    let source = Arc::new(DriveSource {
        asked: std::sync::Mutex::new(Vec::new()),
    });
    let dyn_source: Arc<dyn SabrSegmentSource> = Arc::clone(&source) as Arc<dyn SabrSegmentSource>;
    let _ = wait_for_timeline(&dyn_source).await;
    let asked = source
        .asked
        .lock()
        .map(|asked| asked.clone())
        .unwrap_or_default();
    assert_eq!(asked, vec![1], "the segments the drive asked for");
}
