use model::credentials::Credentials;

use super::*;

/// A stub whose anonymous and signed-in reads count separately and return
/// distinct titles, so cache hits and signed-in reads are told apart.
#[derive(Default)]
struct CredentialStub {
    anonymous: Arc<AtomicUsize>,
    signed_in: Arc<AtomicUsize>,
}

fn video() -> VideoId {
    VideoId::try_new("aaaaaaaaaaa").expect("a valid video ID")
}

fn credentials() -> Credentials {
    // A fake cookie, not a credential.
    Credentials::from_cookie_header("SAPISID=fake; SID=fake").expect("non-blank")
}

impl Extractor for CredentialStub {
    async fn streams(&self, _id: &VideoId) -> Result<Streams, ExtractError> {
        let nth = self.anonymous.fetch_add(1, Ordering::SeqCst);
        Ok(Streams {
            title: Some(format!("anonymous {nth}")),
            ..Streams::default()
        })
    }

    async fn streams_with_credentials(
        &self,
        _id: &VideoId,
        _credentials: &Credentials,
    ) -> Result<Streams, ExtractError> {
        let nth = self.signed_in.fetch_add(1, Ordering::SeqCst);
        Ok(Streams {
            title: Some(format!("signed in {nth}")),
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
async fn signed_in_reads_neither_use_nor_fill_the_shared_cache() {
    let stub = CredentialStub::default();
    let anonymous = stub.anonymous.clone();
    let signed_in = stub.signed_in.clone();
    let cached = CachedExtractor::new(stub, CacheConfig::default());
    let id = video();

    let cached_payload = cached.streams(&id).await.expect("a stream list");
    let first = cached
        .streams_with_credentials(&id, &credentials())
        .await
        .expect("a signed-in stream list");
    let second = cached
        .streams_with_credentials(&id, &credentials())
        .await
        .expect("a signed-in stream list");
    assert_eq!(
        (first.title.as_deref(), second.title.as_deref()),
        (Some("signed in 0"), Some("signed in 1")),
        "every signed-in read goes upstream, never to the anonymous entry"
    );
    assert_eq!(signed_in.load(Ordering::SeqCst), 2);

    let after = cached.streams(&id).await.expect("a stream list");
    assert_eq!(
        after.title, cached_payload.title,
        "the anonymous entry is still the anonymous payload"
    );
    assert_eq!(
        anonymous.load(Ordering::SeqCst),
        1,
        "the anonymous read still hits the cache"
    );
}

#[tokio::test]
async fn signed_in_reads_pass_through_an_arc() {
    let stub = CredentialStub::default();
    let signed_in = stub.signed_in.clone();
    let shared = Arc::new(CachedExtractor::new(stub, CacheConfig::default()));
    let payload = shared
        .streams_with_credentials(&video(), &credentials())
        .await
        .expect("the Arc forwards the signed-in read");
    assert_eq!(payload.title.as_deref(), Some("signed in 0"));
    assert_eq!(signed_in.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn an_extractor_without_credential_support_refuses() {
    let (cached, _next, calls) = cached(Suggestion::Ok, CacheConfig::default());
    let result = cached
        .streams_with_credentials(&video(), &credentials())
        .await;
    assert!(
        matches!(result, Err(ExtractError::CredentialsUnsupported)),
        "the trait default must refuse, not fetch anonymously: {result:?}"
    );
    assert_eq!(calls.load(Ordering::SeqCst), 0, "nothing was fetched");
}
