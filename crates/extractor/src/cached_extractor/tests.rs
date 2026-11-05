//! Unit tests for [`crate::cached_extractor::CachedExtractor`].

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use model::channel::{Channel, ChannelPage, ChannelTabPage};
use model::search::{SearchFilter, SearchResult};
use model::streams::Streams;
use model::video_id::VideoId;

use crate::extract_error::ExtractError;
use crate::extractor::Extractor;

use super::*;

/// A stub `Extractor` whose `suggestions` counts calls and simulates 20 ms
/// of latency so concurrent calls overlap; `fail` makes it return an error.
struct CountingExtractor {
    calls: Arc<AtomicUsize>,
    fail: bool,
}

impl CountingExtractor {
    fn new(fail: bool) -> (Self, Arc<AtomicUsize>) {
        let calls = Arc::new(AtomicUsize::new(0));
        (
            Self {
                calls: calls.clone(),
                fail,
            },
            calls,
        )
    }
}

impl Extractor for CountingExtractor {
    async fn streams(&self, _id: &VideoId) -> Result<Streams, ExtractError> {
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

    async fn suggestions(&self, _query: &str) -> Result<Vec<String>, ExtractError> {
        tokio::time::sleep(Duration::from_millis(20)).await;
        self.calls.fetch_add(1, Ordering::SeqCst);
        if self.fail {
            Err(ExtractError::NotFound)
        } else {
            Ok(vec!["suggestion".to_owned()])
        }
    }

    async fn channel(&self, _id: &str) -> Result<Channel, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn channel_by_name(&self, _name: &str) -> Result<Channel, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn channel_next(&self, _id: &str, _nextpage: &str) -> Result<ChannelPage, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn channel_tab(
        &self,
        _data: &str,
        _nextpage: Option<&str>,
    ) -> Result<ChannelTabPage, ExtractError> {
        Err(ExtractError::NotFound)
    }
}

/// A `CachedExtractor` over a counting stub, with the given config.
fn cached(
    fail: bool,
    config: CacheConfig,
) -> (CachedExtractor<CountingExtractor>, Arc<AtomicUsize>) {
    let (inner, calls) = CountingExtractor::new(fail);
    (CachedExtractor::new(inner, config), calls)
}

#[tokio::test]
async fn identical_second_call_hits_cache() {
    let (extractor, calls) = cached(false, CacheConfig::default());
    assert!(extractor.suggestions("q").await.is_ok());
    assert!(extractor.suggestions("q").await.is_ok());
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn different_keys_hit_inner_once_each() {
    let (extractor, calls) = cached(false, CacheConfig::default());
    assert!(extractor.suggestions("a").await.is_ok());
    assert!(extractor.suggestions("b").await.is_ok());
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn concurrent_identical_calls_share_one_inner_call() {
    let (extractor, calls) = cached(false, CacheConfig::default());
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
async fn errors_are_not_cached() {
    let (extractor, calls) = cached(true, CacheConfig::default());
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
    let (extractor, calls) = cached(false, config);
    assert!(extractor.suggestions("q").await.is_ok());
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(extractor.suggestions("q").await.is_ok());
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}
