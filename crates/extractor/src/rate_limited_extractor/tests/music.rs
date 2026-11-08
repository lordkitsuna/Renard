use super::*;

#[tokio::test]
async fn limiter_paces_music_search_calls() {
    let (stub, calls, _peak) = stub_with_sleep(Duration::ZERO);
    let config = RateLimitConfig {
        requests_per_second: 20,
        burst: 1,
        ..Default::default()
    };
    let extractor = RateLimitedExtractor::new(stub, config);

    let start = Instant::now();
    for _ in 0..5 {
        assert!(
            extractor
                .music_search("q", MusicSearchKind::Songs)
                .await
                .is_err()
        );
    }
    let elapsed = start.elapsed();

    assert_eq!(calls.load(Ordering::SeqCst), 5);
    assert!(elapsed >= Duration::from_millis(150), "took {elapsed:?}");
}
