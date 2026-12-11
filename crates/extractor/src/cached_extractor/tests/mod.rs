//! Unit tests for [`crate::cached_extractor::CachedExtractor`].

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};
use std::time::Duration;

use model::channel::{Channel, ChannelTabPage, StreamsPage};
use model::comments::CommentsPage;
use model::music_search::MusicSearchKind;
use model::playlist::Playlist;
use model::search::{SearchFilter, SearchResult};
use model::streams::Streams;
use model::video_id::VideoId;

use crate::extract_error::ExtractError;
use crate::extractor::Extractor;

use super::*;

/// The next `suggestions` result a [`CountingExtractor`] returns; tests
/// switch it at runtime through [`NextSuggestion`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Suggestion {
    /// Return a value.
    Ok,
    /// Return `ExtractError::Throttled`.
    Throttled,
    /// Return `ExtractError::NotFound`.
    NotFound,
}

impl Suggestion {
    fn as_u8(self) -> u8 {
        match self {
            Suggestion::Ok => 0,
            Suggestion::Throttled => 1,
            Suggestion::NotFound => 2,
        }
    }

    fn from_u8(value: u8) -> Self {
        match value {
            1 => Suggestion::Throttled,
            2 => Suggestion::NotFound,
            _ => Suggestion::Ok,
        }
    }

    /// The error `self` stands for; unreachable for `Suggestion::Ok`.
    fn as_error(self) -> ExtractError {
        match self {
            Suggestion::Ok => unreachable!("only error variants have an error"),
            Suggestion::Throttled => ExtractError::Throttled,
            Suggestion::NotFound => ExtractError::NotFound,
        }
    }
}

/// A handle to switch the next result of a running [`CountingExtractor`].
struct NextSuggestion {
    next: Arc<AtomicU8>,
}

impl NextSuggestion {
    fn new(initial: Suggestion) -> (Self, Arc<AtomicU8>) {
        let next = Arc::new(AtomicU8::new(initial.as_u8()));
        (Self { next: next.clone() }, next)
    }

    fn set(&self, suggestion: Suggestion) {
        self.next.store(suggestion.as_u8(), Ordering::SeqCst);
    }
}

/// A stub `Extractor` whose `suggestions` counts calls, simulates 20 ms of
/// latency so concurrent calls overlap, and returns whatever
/// [`NextSuggestion::set`] last requested.
struct CountingExtractor {
    calls: Arc<AtomicUsize>,
    next: Arc<AtomicU8>,
}

impl Extractor for CountingExtractor {
    async fn streams(&self, _id: &VideoId) -> Result<Streams, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn comments(&self, _id: &VideoId) -> Result<CommentsPage, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn comments_next(
        &self,
        _id: &VideoId,
        _nextpage: &str,
    ) -> Result<CommentsPage, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn search(
        &self,
        _query: &str,
        _filter: SearchFilter,
    ) -> Result<SearchResult, ExtractError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(empty_search_result())
    }

    async fn search_next(&self, _nextpage: &str) -> Result<SearchResult, ExtractError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(empty_search_result())
    }

    async fn music_search(
        &self,
        _query: &str,
        _kind: MusicSearchKind,
    ) -> Result<SearchResult, ExtractError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(empty_search_result())
    }

    async fn music_search_next(&self, _nextpage: &str) -> Result<SearchResult, ExtractError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(empty_search_result())
    }

    async fn suggestions(&self, _query: &str) -> Result<Vec<String>, ExtractError> {
        tokio::time::sleep(Duration::from_millis(20)).await;
        self.calls.fetch_add(1, Ordering::SeqCst);
        match Suggestion::from_u8(self.next.load(Ordering::SeqCst)) {
            Suggestion::Ok => Ok(vec!["suggestion".to_owned()]),
            other => Err(other.as_error()),
        }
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

/// An empty successful search result for the counting stub.
fn empty_search_result() -> SearchResult {
    SearchResult {
        items: Vec::new(),
        nextpage: None,
        suggestion: None,
        corrected: false,
    }
}

/// A `CachedExtractor` over a counting stub with the given config, plus a
/// handle to switch the stub's next result and its call counter.
fn cached(
    suggestion: Suggestion,
    config: CacheConfig,
) -> (
    CachedExtractor<CountingExtractor>,
    NextSuggestion,
    Arc<AtomicUsize>,
) {
    let (next, next_inner) = NextSuggestion::new(suggestion);
    let calls = Arc::new(AtomicUsize::new(0));
    let inner = CountingExtractor {
        calls: calls.clone(),
        next: next_inner,
    };
    (CachedExtractor::new(inner, config), next, calls)
}

mod coalescing;
mod credentials;
mod hit_miss;
mod misc;
mod music;
mod negative_cache;
mod playability;
mod stale;
mod streams_fresh;
mod ttl_expiry;
