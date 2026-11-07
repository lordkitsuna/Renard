//! Unit tests for the rate limit and circuit breaker decorator.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use model::channel::{Channel, ChannelTabPage, StreamsPage};
use model::comments::CommentsPage;
use model::music_search::MusicSearchKind;
use model::playlist::Playlist;
use model::search::{SearchFilter, SearchResult};
use model::streams::Streams;
use model::video_id::VideoId;

use rustypipe::error::{AuthError, Error, ExtractionError, UnavailabilityReason};

use crate::extract_error::ExtractError;
use crate::extractor::Extractor;
use crate::rate_limited_extractor::throttle::is_throttle;
use crate::rate_limited_extractor::{RateLimitConfig, RateLimitedExtractor};

/// A stub `Extractor`: counts its calls, records the peak number of
/// concurrent calls, sleeps a fixed duration per call, and returns a
/// one-shot error (if set) before succeeding with an empty list.
struct Stub {
    calls: Arc<AtomicUsize>,
    concurrent: Arc<AtomicUsize>,
    peak: Arc<AtomicUsize>,
    sleep: Duration,
    one_shot: Arc<Mutex<Option<ExtractError>>>,
}

/// The stub's shared counters and one-shot error slot.
type Handles = (
    Arc<AtomicUsize>,
    Arc<AtomicUsize>,
    Arc<Mutex<Option<ExtractError>>>,
);

impl Stub {
    fn new() -> (Self, Handles) {
        let calls = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        let one_shot = Arc::new(Mutex::new(None));
        (
            Self {
                calls: calls.clone(),
                concurrent: Arc::new(AtomicUsize::new(0)),
                peak: peak.clone(),
                sleep: Duration::ZERO,
                one_shot: one_shot.clone(),
            },
            (calls, peak, one_shot),
        )
    }

    async fn call(&self) -> Result<Vec<String>, ExtractError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let active = self.concurrent.fetch_add(1, Ordering::SeqCst) + 1;
        self.peak.fetch_max(active, Ordering::SeqCst);
        if !self.sleep.is_zero() {
            tokio::time::sleep(self.sleep).await;
        }
        self.concurrent.fetch_sub(1, Ordering::SeqCst);
        match self.one_shot.lock().expect("stub mutex poisoned").take() {
            Some(error) => Err(error),
            None => Ok(Vec::new()),
        }
    }
}

impl Extractor for Stub {
    async fn streams(&self, _video_id: &VideoId) -> Result<Streams, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn comments(&self, _video_id: &VideoId) -> Result<CommentsPage, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn comments_next(
        &self,
        _video_id: &VideoId,
        _nextpage: &str,
    ) -> Result<CommentsPage, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn search(
        &self,
        _query: &str,
        _filter: SearchFilter,
    ) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn search_next(&self, _nextpage: &str) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn music_search(
        &self,
        _query: &str,
        _kind: MusicSearchKind,
    ) -> Result<SearchResult, ExtractError> {
        let _ = self.call().await;
        Err(ExtractError::NotFound)
    }

    async fn music_search_next(&self, _nextpage: &str) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn suggestions(&self, _query: &str) -> Result<Vec<String>, ExtractError> {
        self.call().await
    }

    async fn channel(&self, _id: &str) -> Result<Channel, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn channel_by_name(&self, _name: &str) -> Result<Channel, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn channel_next(&self, _id: &str, _nextpage: &str) -> Result<StreamsPage, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn channel_tab(
        &self,
        _data: &str,
        _nextpage: Option<&str>,
    ) -> Result<ChannelTabPage, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn playlist(&self, _id: &str) -> Result<Playlist, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn playlist_next(&self, _id: &str, _nextpage: &str) -> Result<StreamsPage, ExtractError> {
        Err(ExtractError::NotFound)
    }
}

fn stub_with_sleep(sleep: Duration) -> (Stub, Arc<AtomicUsize>, Arc<AtomicUsize>) {
    let (stub, (calls, peak, _one_shot)) = Stub::new();
    let mut stub = stub;
    stub.sleep = sleep;
    (stub, calls, peak)
}

#[test]
fn is_throttle_recognizes_rate_limit_and_ban_errors() {
    let http_429 = ExtractError::Upstream(Arc::new(Error::HttpStatus(429, "x".into())));
    let botguard = ExtractError::Upstream(Arc::new(Error::Extraction(ExtractionError::Botguard(
        "x".into(),
    ))));
    let unavailable = |reason: UnavailabilityReason| {
        ExtractError::Upstream(Arc::new(Error::Extraction(ExtractionError::Unavailable {
            reason,
            msg: "x".into(),
        })))
    };
    let try_again = unavailable(UnavailabilityReason::TryAgain);
    let ip_ban = unavailable(UnavailabilityReason::IpBan);
    let captcha = unavailable(UnavailabilityReason::Captcha);
    let no_login = ExtractError::Upstream(Arc::new(Error::Auth(AuthError::NoLogin)));
    let http_500 = ExtractError::Upstream(Arc::new(Error::HttpStatus(500, "x".into())));
    let not_found = ExtractError::NotFound;
    let upstream_other = ExtractError::Upstream(Arc::new(Error::Other("x".into())));

    assert!(is_throttle(&http_429));
    assert!(is_throttle(&botguard));
    assert!(is_throttle(&try_again));
    assert!(is_throttle(&ip_ban));
    assert!(is_throttle(&captcha));
    assert!(is_throttle(&no_login));
    assert!(!is_throttle(&http_500));
    assert!(!is_throttle(&not_found));
    assert!(!is_throttle(&upstream_other));
}

#[tokio::test]
async fn limiter_paces_sequential_calls() {
    let (stub, calls, _peak) = stub_with_sleep(Duration::ZERO);
    let config = RateLimitConfig {
        requests_per_second: 20,
        burst: 1,
        ..Default::default()
    };
    let extractor = RateLimitedExtractor::new(stub, config);

    let start = Instant::now();
    for _ in 0..5 {
        assert!(extractor.suggestions("q").await.is_ok());
    }
    let elapsed = start.elapsed();

    assert_eq!(calls.load(Ordering::SeqCst), 5);
    assert!(elapsed >= Duration::from_millis(150), "took {elapsed:?}");
}

#[tokio::test]
async fn limiter_paces_music_search_calls() {
    let (stub, calls, _peak) = stub_with_sleep(Duration::ZERO);
    let config = RateLimitConfig {
        requests_per_second: 20,
        burst: 1,
        ..Default::default()
    };
    let extractor = RateLimitedExtractor::new(stub, config);

    let start = Instant::now();
    for _ in 0..5 {
        assert!(
            extractor
                .music_search("q", MusicSearchKind::Songs)
                .await
                .is_err()
        );
    }
    let elapsed = start.elapsed();

    assert_eq!(calls.load(Ordering::SeqCst), 5);
    assert!(elapsed >= Duration::from_millis(150), "took {elapsed:?}");
}

#[tokio::test]
async fn semaphore_caps_concurrency() {
    let (stub, calls, peak) = stub_with_sleep(Duration::from_millis(50));
    let config = RateLimitConfig {
        max_concurrent: 2,
        ..Default::default()
    };
    let extractor = Arc::new(RateLimitedExtractor::new(stub, config));

    let mut handles = Vec::new();
    for _ in 0..6 {
        let extractor = extractor.clone();
        handles.push(tokio::spawn(
            async move { extractor.suggestions("q").await },
        ));
    }
    for handle in handles {
        assert!(handle.await.unwrap().is_ok());
    }

    assert_eq!(calls.load(Ordering::SeqCst), 6);
    assert_eq!(peak.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn breaker_opens_on_throttle_and_resets_after_success() {
    let (stub, (calls, _peak, one_shot)) = Stub::new();
    let config = RateLimitConfig {
        backoff_initial: Duration::from_millis(100),
        backoff_max: Duration::from_secs(1),
        ..Default::default()
    };
    let extractor = RateLimitedExtractor::new(stub, config);

    // First call hits the throttle error and opens the breaker for 100 ms.
    one_shot
        .lock()
        .expect("stub mutex poisoned")
        .replace(ExtractError::Upstream(Arc::new(Error::HttpStatus(
            429,
            "x".into(),
        ))));
    assert!(extractor.suggestions("q").await.is_err());
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    // While open, calls fail fast without reaching the inner extractor.
    assert!(matches!(
        extractor.suggestions("q").await,
        Err(ExtractError::Throttled)
    ));
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    // After the backoff elapses, the inner extractor is called again.
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(extractor.suggestions("q").await.is_ok());
    assert_eq!(calls.load(Ordering::SeqCst), 2);

    // The success above reset the backoff to 100 ms, so this throttle error
    // opens the breaker for 100 ms.
    one_shot
        .lock()
        .expect("stub mutex poisoned")
        .replace(ExtractError::Upstream(Arc::new(Error::HttpStatus(
            429,
            "x".into(),
        ))));
    assert!(extractor.suggestions("q").await.is_err());
    assert_eq!(calls.load(Ordering::SeqCst), 3);
    tokio::time::sleep(Duration::from_millis(150)).await;

    // The next throttle (no success in between) doubles the backoff to
    // 200 ms.
    one_shot
        .lock()
        .expect("stub mutex poisoned")
        .replace(ExtractError::Upstream(Arc::new(Error::HttpStatus(
            429,
            "x".into(),
        ))));
    assert!(extractor.suggestions("q").await.is_err());
    assert_eq!(calls.load(Ordering::SeqCst), 4);
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(matches!(
        extractor.suggestions("q").await,
        Err(ExtractError::Throttled)
    ));
    assert_eq!(calls.load(Ordering::SeqCst), 4);

    // After the doubled backoff elapses, a success resets the backoff to the
    // initial value, so the next throttle error only waits 100 ms again.
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(extractor.suggestions("q").await.is_ok());
    assert_eq!(calls.load(Ordering::SeqCst), 5);
    one_shot
        .lock()
        .expect("stub mutex poisoned")
        .replace(ExtractError::Upstream(Arc::new(Error::HttpStatus(
            429,
            "x".into(),
        ))));
    assert!(extractor.suggestions("q").await.is_err());
    assert_eq!(calls.load(Ordering::SeqCst), 6);
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(extractor.suggestions("q").await.is_ok());
    assert_eq!(calls.load(Ordering::SeqCst), 7);
}

#[tokio::test]
async fn non_throttle_errors_never_open_the_breaker() {
    let (stub, (calls, _peak, one_shot)) = Stub::new();
    let config = RateLimitConfig {
        backoff_initial: Duration::from_millis(100),
        ..Default::default()
    };
    let extractor = RateLimitedExtractor::new(stub, config);

    one_shot
        .lock()
        .expect("stub mutex poisoned")
        .replace(ExtractError::Upstream(Arc::new(Error::Other("x".into()))));
    assert!(extractor.suggestions("q").await.is_err());
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    // The breaker stayed closed: the next call reaches the inner extractor.
    assert!(extractor.suggestions("q").await.is_ok());
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}
