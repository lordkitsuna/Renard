use super::*;

/// A stub whose `streams` counts calls and returns a distinct title each
/// time, so the cache and a fresh read are told apart by content.
#[derive(Default)]
struct StreamsStub {
    calls: Arc<AtomicUsize>,
}

impl StreamsStub {
    fn video() -> VideoId {
        VideoId::try_new("aaaaaaaaaaa").expect("a valid video ID")
    }
}

impl Extractor for StreamsStub {
    async fn streams(&self, _id: &VideoId) -> Result<Streams, ExtractError> {
        let nth = self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(Streams {
            title: Some(format!("call {nth}")),
            ..Streams::default()
        })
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
        Err(ExtractError::NotFound)
    }

    async fn search_next(&self, _token: &str) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn music_search(
        &self,
        _query: &str,
        _kind: MusicSearchKind,
    ) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn music_search_next(&self, _token: &str) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn suggestions(&self, _query: &str) -> Result<Vec<String>, ExtractError> {
        Err(ExtractError::NotFound)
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

#[tokio::test]
async fn streams_fresh_bypasses_and_does_not_fill_the_cache() {
    let calls = Arc::new(AtomicUsize::new(0));
    let cached = CachedExtractor::new(
        StreamsStub {
            calls: calls.clone(),
        },
        CacheConfig::default(),
    );
    let id = StreamsStub::video();

    let first = cached.streams(&id).await.expect("a stream list");
    let second = cached.streams(&id).await.expect("a stream list");
    assert_eq!(
        calls.load(Ordering::SeqCst),
        1,
        "the second read hits the cache"
    );
    assert_eq!(
        first.title, second.title,
        "a cached read repeats the payload"
    );

    let fresh = cached
        .streams_fresh(&id)
        .await
        .expect("a fresh stream list");
    assert_eq!(
        calls.load(Ordering::SeqCst),
        2,
        "the fresh read goes upstream"
    );
    assert_ne!(
        fresh.title, first.title,
        "the fresh read sees the new payload"
    );

    let third = cached.streams(&id).await.expect("a stream list");
    assert_eq!(
        calls.load(Ordering::SeqCst),
        2,
        "the plain read still hits the cache"
    );
    assert_eq!(
        third.title, first.title,
        "the fresh read did not replace the cached payload"
    );
}
