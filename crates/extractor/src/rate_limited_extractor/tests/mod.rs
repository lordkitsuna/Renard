//! Unit tests for the rate limit and circuit breaker decorator.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use model::channel::{Channel, ChannelTabPage, StreamsPage};
use model::comments::CommentsPage;
use model::credentials::Credentials;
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

    async fn streams_with_credentials(
        &self,
        _video_id: &VideoId,
        _credentials: &Credentials,
    ) -> Result<Streams, ExtractError> {
        self.call().await.map(|_| Streams::default())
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

mod circuit;
mod credentials;
mod limiter;
mod misc;
mod music;
