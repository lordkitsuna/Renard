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

/// A refusal of this server's address (bot check, captcha, "try again
/// later") is the upstream refusing, like a throttle: the last good value
/// is served. A lasting answer about the content is never replaced.
#[test]
fn address_refusals_are_stale_eligible_and_lasting_answers_are_not() {
    use crate::cached_extractor::stale::is_stale_eligible;
    use crate::extract_error::UnavailableKind;

    let refused = ExtractError::Unavailable {
        reason: "try again later".to_owned(),
        kind: UnavailableKind::Refused,
    };
    assert!(is_stale_eligible(&refused), "{refused:?}");
    let bot_check = ExtractError::unavailable("Sign in to confirm you're not a bot");
    assert!(is_stale_eligible(&bot_check), "{bot_check:?}");
    assert!(
        is_stale_eligible(&ExtractError::Throttled),
        "a throttle serves the stale value"
    );

    let private = ExtractError::Unavailable {
        reason: "This video is private".to_owned(),
        kind: UnavailableKind::Private,
    };
    assert!(!is_stale_eligible(&private), "{private:?}");
    let age = ExtractError::unavailable("Sign in to confirm your age");
    assert!(!is_stale_eligible(&age), "{age:?}");
    assert!(
        !is_stale_eligible(&ExtractError::NotFound),
        "not found is a lasting answer"
    );
}
