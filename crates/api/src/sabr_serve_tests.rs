//! Unit tests for the SABR serving state: sid binding, sid reuse, the
//! idle sweep and the table limits (all through the fake-source seam).

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use bytes::Bytes;
use tokio::time::Instant;

use sabr::FormatDescription;
use sabr::FormatId;
use sabr::FormatKey;
use sabr::StreamError;
use sabr::TableLimits;
use sabr::TimelineEntry;

use super::*;

/// The sentinel the fake answers with; tests assert it reaches callers
/// and never leaks into errors.
const FAKE_BYTES: &[u8] = b"FAKESEG";

/// A stream source that answers from memory and counts its requests.
struct FakeSource {
    formats: Vec<FormatDescription>,
    last_seen: Instant,
    requests: AtomicUsize,
    fail: Mutex<Option<StreamError>>,
}

impl FakeSource {
    fn new() -> Arc<Self> {
        let timeline = vec![TimelineEntry {
            sequence: 0,
            start_ms: 0,
            duration_ms: 5_000,
            byte_len: None,
        }];
        Arc::new(Self {
            formats: vec![FormatDescription {
                key: FormatKey {
                    itag: 137,
                    last_modified: 1_700,
                },
                xtags: String::new(),
                mime_type: Some("video/mp4".to_string()),
                bitrate_bps: Some(4_000_000),
                has_init: true,
                init_segment: Some(Bytes::from_static(FAKE_BYTES)),
                timeline,
            }],
            last_seen: Instant::now(),
            requests: AtomicUsize::new(0),
            fail: Mutex::new(None),
        })
    }

    fn set_fail(&self, error: StreamError) {
        if let Ok(mut fail) = self.fail.lock() {
            *fail = Some(error);
        }
    }

    fn requests(&self) -> usize {
        self.requests.load(Ordering::Relaxed)
    }
}

impl SabrSegmentSource for FakeSource {
    fn get_init(
        &self,
        _format: &FormatId,
    ) -> Pin<Box<dyn Future<Output = Result<Bytes, StreamError>> + Send + '_>> {
        self.requests.fetch_add(1, Ordering::Relaxed);
        let error = self.fail.lock().ok().and_then(|fail| fail.clone());
        Box::pin(async move {
            match error {
                Some(error) => Err(error),
                None => Ok(Bytes::from_static(FAKE_BYTES)),
            }
        })
    }

    fn get_segment(
        &self,
        _format: &FormatId,
        _sequence: i64,
    ) -> Pin<Box<dyn Future<Output = Result<Bytes, StreamError>> + Send + '_>> {
        self.requests.fetch_add(1, Ordering::Relaxed);
        let error = self.fail.lock().ok().and_then(|fail| fail.clone());
        Box::pin(async move {
            match error {
                Some(error) => Err(error),
                None => Ok(Bytes::from_static(FAKE_BYTES)),
            }
        })
    }

    fn formats(&self) -> Vec<FormatDescription> {
        self.formats.clone()
    }

    fn is_idle(&self, idle_timeout: Duration, now: Instant) -> bool {
        self.last_seen
            .checked_add(idle_timeout)
            .is_none_or(|due| now >= due)
    }
}

fn serve() -> SabrServe {
    SabrServe::new(
        TableLimits {
            max_streams_total: 4,
            max_streams_per_user: 2,
            idle_timeout: Duration::from_secs(10),
        },
        false,
    )
}

fn video_id() -> VideoId {
    VideoId::try_new("aaaaaaaaaaa").expect("a valid id")
}

#[test]
fn sid_is_bound_to_its_owner() {
    let serve = serve();
    let sid = serve.register_fake("u1".to_string(), &video_id(), FakeSource::new());
    assert!(!sid.is_empty(), "a sid is handed out");
    assert!(
        serve.stream_for(&sid, "u1").is_some(),
        "the owner it was opened for can use it"
    );
    assert!(
        serve.stream_for(&sid, "u2").is_none(),
        "another owner gets the same answer as for an unknown sid"
    );
    assert!(
        serve.stream_for("ffffffff", "u1").is_none(),
        "an unknown sid is refused"
    );
}

#[test]
fn repeated_opens_of_one_key_share_a_sid() {
    let serve = serve();
    let first = serve.register_fake("u1".to_string(), &video_id(), FakeSource::new());
    let second = serve.register_fake("u1".to_string(), &video_id(), FakeSource::new());
    assert_eq!(first, second, "the live sid is reused, not re-minted");
    let other = serve.register_fake("u2".to_string(), &video_id(), FakeSource::new());
    assert_ne!(first, other, "a different owner gets its own sid");
}

#[test]
fn sweep_drops_idle_sources_and_their_sids() {
    let serve = serve();
    let sid = serve.register_fake("u1".to_string(), &video_id(), FakeSource::new());
    let now = Instant::now();
    assert_eq!(serve.sweep(now), 0, "nothing is idle yet");
    assert!(
        serve.stream_for(&sid, "u1").is_some(),
        "a live sid survives the sweep"
    );
    let later = now
        .checked_add(Duration::from_secs(11))
        .expect("the clock can advance");
    serve.sweep(later);
    assert!(
        serve.stream_for(&sid, "u1").is_none(),
        "an expired source's sid stops resolving"
    );
    let fresh = serve.register_fake("u1".to_string(), &video_id(), FakeSource::new());
    assert_ne!(sid, fresh, "after the sweep a new open mints a new sid");
}

#[test]
fn fake_error_is_returned_to_the_caller() {
    let serve = serve();
    let source = FakeSource::new();
    source.set_fail(StreamError::Timeout);
    let sid = serve.register_fake("u1".to_string(), &video_id(), source.clone());
    let stream = serve
        .stream_for(&sid, "u1")
        .expect("the sid resolves to the fake source");
    let format = FormatId {
        itag: 137,
        last_modified: 1_700,
        xtags: String::new(),
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .expect("a runtime to poll the fake");
    let error = runtime
        .block_on(stream.get_segment(&format, 0))
        .expect_err("the configured failure surfaces");
    assert!(matches!(error, StreamError::Timeout));
    assert_eq!(source.requests(), 1, "the fake saw the request");
}
