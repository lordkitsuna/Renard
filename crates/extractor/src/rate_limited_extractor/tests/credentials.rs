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

/// YouTube's guest refusal as the rate layer sees it.
fn bot_check() -> ExtractError {
    crate::extract_error::map_error(Error::Extraction(ExtractionError::Unavailable {
        reason: UnavailabilityReason::IpBan,
        msg: "Sign in to confirm you're not a bot".into(),
    }))
}

/// fix-guest-cutoff: a guest bot check stops guest fetches for the backoff
/// (they used to keep hitting YouTube), while the signed-in retry that
/// usually gets past it still goes out.
#[tokio::test]
async fn a_guest_bot_check_stops_guests_but_not_signed_in_fetches() {
    let (stub, (calls, _peak, one_shot)) = Stub::new();
    let config = RateLimitConfig {
        backoff_initial: Duration::from_millis(200),
        ..Default::default()
    };
    let extractor = RateLimitedExtractor::new(stub, config);

    one_shot
        .lock()
        .expect("stub mutex poisoned")
        .replace(bot_check());
    assert!(extractor.suggestions("q").await.is_err());
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    let guest = extractor.suggestions("q").await;
    assert!(
        matches!(guest, Err(ExtractError::Throttled)),
        "guests wait out the backoff: {guest:?}"
    );
    assert!(
        guest.as_ref().is_err_and(ExtractError::is_guest_refusal),
        "and a viewer may retry signed in"
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1, "without a request");

    let signed_in = extractor
        .streams_with_credentials(&video(), &credentials())
        .await;
    assert!(
        signed_in.is_ok(),
        "the signed-in fetch goes out: {signed_in:?}"
    );
    assert_eq!(calls.load(Ordering::SeqCst), 2);

    tokio::time::sleep(Duration::from_millis(250)).await;
    assert!(
        extractor.suggestions("q").await.is_ok(),
        "guests go out again after the backoff"
    );
}

/// A bot check on a signed-in fetch is that account's, not the server's
/// guests': it opens no cutoff.
#[tokio::test]
async fn a_signed_in_bot_check_opens_no_cutoff() {
    let (stub, (calls, _peak, one_shot)) = Stub::new();
    let extractor = RateLimitedExtractor::new(stub, RateLimitConfig::default());
    one_shot
        .lock()
        .expect("stub mutex poisoned")
        .replace(bot_check());
    assert!(
        extractor
            .streams_with_credentials(&video(), &credentials())
            .await
            .is_err()
    );
    assert!(
        extractor.suggestions("q").await.is_ok(),
        "guests still go out"
    );
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}
