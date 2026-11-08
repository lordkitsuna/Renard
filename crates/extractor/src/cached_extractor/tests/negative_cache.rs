use super::*;

#[tokio::test]
async fn errors_are_not_cached() {
    let (extractor, _next, calls) = cached(Suggestion::NotFound, CacheConfig::default());
    assert!(extractor.suggestions("q").await.is_err());
    assert!(extractor.suggestions("q").await.is_err());
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}
