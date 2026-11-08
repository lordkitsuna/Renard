use super::*;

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
