use super::*;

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
