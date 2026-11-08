use super::*;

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
