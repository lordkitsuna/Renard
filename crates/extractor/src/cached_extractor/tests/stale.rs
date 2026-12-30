use super::*;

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
