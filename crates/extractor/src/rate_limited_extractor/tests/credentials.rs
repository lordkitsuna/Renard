use super::*;

fn video() -> VideoId {
    VideoId::try_new("aaaaaaaaaaa").expect("a valid video ID")
}

fn credentials() -> Credentials {
    // A fake cookie, not a credential.
    Credentials::from_cookie_header("SAPISID=fake; SID=fake").expect("non-blank")
}

#[test]
fn a_rejected_cookie_is_not_a_throttle() {
    assert!(!is_throttle(&ExtractError::CredentialsRejected));
}

#[tokio::test]
async fn a_rejected_cookie_never_opens_the_shared_breaker() {
    let (stub, (calls, _peak, one_shot)) = Stub::new();
    let config = RateLimitConfig {
        backoff_initial: Duration::from_millis(100),
        ..Default::default()
    };
    let extractor = RateLimitedExtractor::new(stub, config);

    one_shot
        .lock()
        .expect("stub mutex poisoned")
        .replace(ExtractError::CredentialsRejected);
    let result = extractor
        .streams_with_credentials(&video(), &credentials())
        .await;
    assert!(
        matches!(result, Err(ExtractError::CredentialsRejected)),
        "the rejection reaches the caller: {result:?}"
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    // Everyone else's requests still go through.
    assert!(extractor.suggestions("q").await.is_ok());
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn signed_in_reads_respect_an_open_breaker() {
    let (stub, (calls, _peak, one_shot)) = Stub::new();
    let config = RateLimitConfig {
        backoff_initial: Duration::from_millis(100),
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
    assert!(extractor.suggestions("q").await.is_err());
    let result = extractor
        .streams_with_credentials(&video(), &credentials())
        .await;
    assert!(
        matches!(result, Err(ExtractError::Throttled)),
        "an open breaker fails a signed-in read fast too: {result:?}"
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1, "never reached upstream");
}
