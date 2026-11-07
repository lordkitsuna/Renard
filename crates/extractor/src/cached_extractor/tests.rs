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

#[tokio::test]
async fn identical_second_call_hits_cache() {
    let (extractor, _next, calls) = cached(Suggestion::Ok, CacheConfig::default());
    assert!(extractor.suggestions("q").await.is_ok());
    assert!(extractor.suggestions("q").await.is_ok());
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn different_keys_hit_inner_once_each() {
    let (extractor, _next, calls) = cached(Suggestion::Ok, CacheConfig::default());
    assert!(extractor.suggestions("a").await.is_ok());
    assert!(extractor.suggestions("b").await.is_ok());
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn concurrent_identical_calls_share_one_inner_call() {
    let (extractor, _next, calls) = cached(Suggestion::Ok, CacheConfig::default());
    let (r0, r1, r2, r3, r4, r5, r6, r7, r8, r9) = tokio::join!(
        extractor.suggestions("q"),
        extractor.suggestions("q"),
        extractor.suggestions("q"),
        extractor.suggestions("q"),
        extractor.suggestions("q"),
        extractor.suggestions("q"),
        extractor.suggestions("q"),
        extractor.suggestions("q"),
        extractor.suggestions("q"),
        extractor.suggestions("q"),
    );
    for result in [r0, r1, r2, r3, r4, r5, r6, r7, r8, r9] {
        assert!(result.is_ok());
    }
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn music_search_caches_per_kind_and_query() {
    let (extractor, _next, calls) = cached(Suggestion::Ok, CacheConfig::default());
    assert!(
        extractor
            .music_search("q", MusicSearchKind::Songs)
            .await
            .is_ok()
    );
    assert!(
        extractor
            .music_search("q", MusicSearchKind::Songs)
            .await
            .is_ok()
    );
    assert_eq!(
        calls.load(Ordering::SeqCst),
        1,
        "same kind and query hit the cache"
    );
    assert!(
        extractor
            .music_search("q", MusicSearchKind::Albums)
            .await
            .is_ok()
    );
    assert_eq!(
        calls.load(Ordering::SeqCst),
        2,
        "same query, different kind misses"
    );
}

#[tokio::test]
async fn music_search_and_search_keys_never_collide() {
    let (extractor, _next, calls) = cached(Suggestion::Ok, CacheConfig::default());
    assert!(
        extractor
            .music_search("q", MusicSearchKind::Songs)
            .await
            .is_ok()
    );
    assert!(extractor.search("q", SearchFilter::All).await.is_ok());
    assert_eq!(
        calls.load(Ordering::SeqCst),
        2,
        "music and normal search keys never collide"
    );
}

#[tokio::test]
async fn music_search_next_same_token_hits_cache() {
    let (extractor, _next, calls) = cached(Suggestion::Ok, CacheConfig::default());
    assert!(extractor.music_search_next("token").await.is_ok());
    assert!(extractor.music_search_next("token").await.is_ok());
    assert_eq!(calls.load(Ordering::SeqCst), 1, "same token hits the cache");
}

#[tokio::test]
async fn errors_are_not_cached() {
    let (extractor, _next, calls) = cached(Suggestion::NotFound, CacheConfig::default());
    assert!(extractor.suggestions("q").await.is_err());
    assert!(extractor.suggestions("q").await.is_err());
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn expired_entries_are_fetched_again() {
    let config = CacheConfig {
        suggestions_ttl: Duration::from_millis(100),
        ..Default::default()
    };
    let (extractor, _next, calls) = cached(Suggestion::Ok, config);
    assert!(extractor.suggestions("q").await.is_ok());
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(extractor.suggestions("q").await.is_ok());
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn throttled_error_after_expiry_returns_stale_value() {
    let config = CacheConfig {
        suggestions_ttl: Duration::from_millis(50),
        suggestions_stale_ttl: Duration::from_secs(1),
        ..Default::default()
    };
    let (extractor, next, calls) = cached(Suggestion::Ok, config);
    assert!(extractor.suggestions("q").await.is_ok());
    tokio::time::sleep(Duration::from_millis(100)).await;
    next.set(Suggestion::Throttled);
    let result = extractor.suggestions("q").await;
    assert!(result.is_ok(), "expected the stale value, got {result:?}");
    assert_eq!(
        calls.load(Ordering::SeqCst),
        2,
        "the stale path refetches once"
    );
}

#[tokio::test]
async fn not_found_after_expiry_returns_error_not_stale() {
    let config = CacheConfig {
        suggestions_ttl: Duration::from_millis(50),
        suggestions_stale_ttl: Duration::from_secs(1),
        ..Default::default()
    };
    let (extractor, next, calls) = cached(Suggestion::Ok, config);
    assert!(extractor.suggestions("q").await.is_ok());
    tokio::time::sleep(Duration::from_millis(100)).await;
    next.set(Suggestion::NotFound);
    let result = extractor.suggestions("q").await;
    assert!(result.is_err(), "expected the error, got {result:?}");
    assert_eq!(
        calls.load(Ordering::SeqCst),
        2,
        "the fetch is attempted once"
    );
}

#[tokio::test]
async fn expired_stale_entry_after_throttled_returns_error() {
    let config = CacheConfig {
        suggestions_ttl: Duration::from_millis(50),
        suggestions_stale_ttl: Duration::from_millis(150),
        ..Default::default()
    };
    let (extractor, next, calls) = cached(Suggestion::Ok, config);
    assert!(extractor.suggestions("q").await.is_ok());
    tokio::time::sleep(Duration::from_millis(200)).await;
    next.set(Suggestion::Throttled);
    let result = extractor.suggestions("q").await;
    assert!(result.is_err(), "expected the error, got {result:?}");
    assert_eq!(
        calls.load(Ordering::SeqCst),
        2,
        "the fetch is attempted once"
    );
}

#[test]
fn default_stale_ttls_match_design() {
    let config = CacheConfig::default();
    assert!(
        config.streams_stale_ttl < Duration::from_secs(6 * 60 * 60),
        "streams stale ttl {:?} must stay under 6 h",
        config.streams_stale_ttl
    );
    let day = Duration::from_secs(24 * 60 * 60);
    assert_eq!(config.search_stale_ttl, day);
    assert_eq!(config.search_next_stale_ttl, day);
    assert_eq!(config.suggestions_stale_ttl, day);
    assert_eq!(config.channel_stale_ttl, day);
    assert_eq!(config.channel_by_name_stale_ttl, day);
    assert_eq!(config.channel_next_stale_ttl, day);
    assert_eq!(config.channel_tab_stale_ttl, day);
}
