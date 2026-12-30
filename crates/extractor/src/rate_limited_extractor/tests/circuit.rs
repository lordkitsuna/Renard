use super::*;

#[tokio::test]
async fn breaker_opens_on_throttle_and_resets_after_success() {
    let (stub, (calls, _peak, one_shot)) = Stub::new();
    let config = RateLimitConfig {
        backoff_initial: Duration::from_millis(100),
        backoff_max: Duration::from_secs(1),
        ..Default::default()
    };
    let extractor = RateLimitedExtractor::new(stub, config);

    // First call hits the throttle error and opens the breaker for 100 ms.
    one_shot
        .lock()
        .expect("stub mutex poisoned")
        .replace(ExtractError::Upstream(Arc::new(Error::HttpStatus(
            429,
            "x".into(),
        ))));
    assert!(extractor.suggestions("q").await.is_err());
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    // While open, calls fail fast without reaching the inner extractor.
    assert!(matches!(
        extractor.suggestions("q").await,
        Err(ExtractError::Throttled)
    ));
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    // After the backoff elapses, the inner extractor is called again.
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(extractor.suggestions("q").await.is_ok());
    assert_eq!(calls.load(Ordering::SeqCst), 2);

    // The success above reset the backoff to 100 ms, so this throttle error
    // opens the breaker for 100 ms.
    one_shot
        .lock()
        .expect("stub mutex poisoned")
        .replace(ExtractError::Upstream(Arc::new(Error::HttpStatus(
            429,
            "x".into(),
        ))));
    assert!(extractor.suggestions("q").await.is_err());
    assert_eq!(calls.load(Ordering::SeqCst), 3);
    tokio::time::sleep(Duration::from_millis(150)).await;

    // The next throttle (no success in between) doubles the backoff to
    // 200 ms.
    one_shot
        .lock()
        .expect("stub mutex poisoned")
        .replace(ExtractError::Upstream(Arc::new(Error::HttpStatus(
            429,
            "x".into(),
        ))));
    assert!(extractor.suggestions("q").await.is_err());
    assert_eq!(calls.load(Ordering::SeqCst), 4);
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(matches!(
        extractor.suggestions("q").await,
        Err(ExtractError::Throttled)
    ));
    assert_eq!(calls.load(Ordering::SeqCst), 4);

    // After the doubled backoff elapses, a success resets the backoff to the
    // initial value, so the next throttle error only waits 100 ms again.
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(extractor.suggestions("q").await.is_ok());
    assert_eq!(calls.load(Ordering::SeqCst), 5);
    one_shot
        .lock()
        .expect("stub mutex poisoned")
        .replace(ExtractError::Upstream(Arc::new(Error::HttpStatus(
            429,
            "x".into(),
        ))));
    assert!(extractor.suggestions("q").await.is_err());
    assert_eq!(calls.load(Ordering::SeqCst), 6);
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(extractor.suggestions("q").await.is_ok());
    assert_eq!(calls.load(Ordering::SeqCst), 7);
}

#[tokio::test]
async fn non_throttle_errors_never_open_the_breaker() {
    let (stub, (calls, _peak, one_shot)) = Stub::new();
    let config = RateLimitConfig {
        backoff_initial: Duration::from_millis(100),
        ..Default::default()
    };
    let extractor = RateLimitedExtractor::new(stub, config);

    one_shot
        .lock()
        .expect("stub mutex poisoned")
        .replace(ExtractError::Upstream(Arc::new(Error::Other("x".into()))));
    assert!(extractor.suggestions("q").await.is_err());
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    // The breaker stayed closed: the next call reaches the inner extractor.
    assert!(extractor.suggestions("q").await.is_ok());
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn calls_waiting_for_their_turn_see_a_cutoff_opened_meanwhile() {
    let (mut stub, (calls, _peak, one_shot)) = Stub::new();
    stub.sleep = Duration::from_millis(100);
    let config = RateLimitConfig {
        max_concurrent: 1,
        backoff_initial: Duration::from_secs(60),
        ..Default::default()
    };
    let extractor = RateLimitedExtractor::new(stub, config);
    one_shot
        .lock()
        .expect("stub mutex poisoned")
        .replace(ExtractError::Upstream(Arc::new(Error::HttpStatus(
            429,
            "x".into(),
        ))));

    // The first call holds the only slot and comes back throttled; the
    // second waited for that slot and must not go out after the cutoff.
    let (first, second) = tokio::join!(extractor.suggestions("a"), extractor.suggestions("b"));
    assert!(
        matches!(first, Err(ExtractError::Upstream(_))),
        "the first call reaches the stub and sees its 429: {first:?}"
    );
    assert!(
        matches!(second, Err(ExtractError::Throttled)),
        "the waiting call fails like a paused one: {second:?}"
    );
    assert_eq!(
        calls.load(Ordering::SeqCst),
        1,
        "only the first call reached the stub"
    );
}
