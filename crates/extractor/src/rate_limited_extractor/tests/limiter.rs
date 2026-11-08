use super::*;

#[tokio::test]
async fn limiter_paces_sequential_calls() {
    let (stub, calls, _peak) = stub_with_sleep(Duration::ZERO);
    let config = RateLimitConfig {
        requests_per_second: 20,
        burst: 1,
        ..Default::default()
    };
    let extractor = RateLimitedExtractor::new(stub, config);

    let start = Instant::now();
    for _ in 0..5 {
        assert!(extractor.suggestions("q").await.is_ok());
    }
    let elapsed = start.elapsed();

    assert_eq!(calls.load(Ordering::SeqCst), 5);
    assert!(elapsed >= Duration::from_millis(150), "took {elapsed:?}");
}

#[tokio::test]
async fn semaphore_caps_concurrency() {
    let (stub, calls, peak) = stub_with_sleep(Duration::from_millis(50));
    let config = RateLimitConfig {
        max_concurrent: 2,
        ..Default::default()
    };
    let extractor = Arc::new(RateLimitedExtractor::new(stub, config));

    let mut handles = Vec::new();
    for _ in 0..6 {
        let extractor = extractor.clone();
        handles.push(tokio::spawn(
            async move { extractor.suggestions("q").await },
        ));
    }
    for handle in handles {
        assert!(handle.await.unwrap().is_ok());
    }

    assert_eq!(calls.load(Ordering::SeqCst), 6);
    assert_eq!(peak.load(Ordering::SeqCst), 2);
}
