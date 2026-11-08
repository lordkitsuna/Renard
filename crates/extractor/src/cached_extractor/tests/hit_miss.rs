use super::*;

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
