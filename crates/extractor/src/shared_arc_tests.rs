//! Tests for the [`Extractor`] impl on `Arc<E>` (in `shared_arc.rs`).

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use model::channel::{Channel, ChannelTabPage, StreamsPage};
use model::comments::CommentsPage;
use model::music_search::MusicSearchKind;
use model::playlist::Playlist;
use model::search::{SearchFilter, SearchResult};
use model::streams::Streams;
use model::video_id::VideoId;

use crate::extract_error::ExtractError;
use crate::extractor::Extractor;

#[derive(Clone)]
struct Counters {
    streams: Arc<AtomicUsize>,
    search: Arc<AtomicUsize>,
    suggestions: Arc<AtomicUsize>,
}

struct Stub {
    counters: Counters,
}

impl Stub {
    fn new() -> (Self, Counters) {
        let counters = Counters {
            streams: Arc::new(AtomicUsize::new(0)),
            search: Arc::new(AtomicUsize::new(0)),
            suggestions: Arc::new(AtomicUsize::new(0)),
        };
        (
            Self {
                counters: counters.clone(),
            },
            counters,
        )
    }
}

impl Extractor for Stub {
    async fn streams(&self, _video_id: &VideoId) -> Result<Streams, ExtractError> {
        self.counters.streams.fetch_add(1, Ordering::Relaxed);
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
        self.counters.search.fetch_add(1, Ordering::Relaxed);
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
        Err(ExtractError::NotFound)
    }

    async fn music_search_next(&self, _nextpage: &str) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn suggestions(&self, _query: &str) -> Result<Vec<String>, ExtractError> {
        self.counters.suggestions.fetch_add(1, Ordering::Relaxed);
        Ok(vec!["stub-suggestion".to_owned()])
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

fn video_id() -> VideoId {
    VideoId::try_new("dQw4w9WgXcQ").expect("valid video id")
}

#[tokio::test]
async fn arc_extractor_delegates_calls_to_inner() {
    let (stub, counters) = Stub::new();
    let arc = Arc::new(stub);

    let id = video_id();
    assert!(matches!(
        arc.streams(&id).await,
        Err(ExtractError::NotFound)
    ));
    assert!(matches!(
        arc.search("q", SearchFilter::All).await,
        Err(ExtractError::NotFound)
    ));
    assert!(matches!(
        arc.suggestions("q").await,
        Ok(s) if s == vec!["stub-suggestion".to_owned()]
    ));

    assert_eq!(counters.streams.load(Ordering::Relaxed), 1);
    assert_eq!(counters.search.load(Ordering::Relaxed), 1);
    assert_eq!(counters.suggestions.load(Ordering::Relaxed), 1);
}

#[tokio::test]
async fn arc_extractor_clones_share_one_instance() {
    let (stub, counters) = Stub::new();
    let arc = Arc::new(stub);
    let a = arc.clone();
    let b = arc.clone();

    let id = video_id();
    let _ = a.streams(&id).await;
    let _ = b.streams(&id).await;
    let _ = a.suggestions("q").await;

    assert_eq!(counters.streams.load(Ordering::Relaxed), 2);
}

async fn generic_call<E: Extractor + Sync>(e: &E) -> Result<Vec<String>, ExtractError> {
    e.suggestions("q").await
}

#[tokio::test]
async fn arc_extractor_usable_as_generic_extractor() {
    let (stub, counters) = Stub::new();
    let arc = Arc::new(stub);

    assert!(matches!(
        generic_call(&arc).await,
        Ok(s) if s == vec!["stub-suggestion".to_owned()]
    ));
    assert_eq!(counters.suggestions.load(Ordering::Relaxed), 1);
}
