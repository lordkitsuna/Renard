use super::*;

#[test]
fn is_throttle_recognizes_rate_limit_and_ban_errors() {
    let http_429 = ExtractError::Upstream(Arc::new(Error::HttpStatus(429, "x".into())));
    let botguard = ExtractError::Upstream(Arc::new(Error::Extraction(ExtractionError::Botguard(
        "x".into(),
    ))));
    // fix-guest-cutoff: the refusals in the shape production hands the
    // rate layer (rustypipe's error through `map_error`). The old test
    // built rustypipe's own shape, which never gets this far, so it passed
    // while a real bot check never opened the breaker.
    let unavailable = |reason: UnavailabilityReason| {
        crate::extract_error::map_error(Error::Extraction(ExtractionError::Unavailable {
            reason,
            msg: "x".into(),
        }))
    };
    let try_again = unavailable(UnavailabilityReason::TryAgain);
    let ip_ban = unavailable(UnavailabilityReason::IpBan);
    let captcha = unavailable(UnavailabilityReason::Captcha);
    let no_login = ExtractError::Upstream(Arc::new(Error::Auth(AuthError::NoLogin)));
    let http_500 = ExtractError::Upstream(Arc::new(Error::HttpStatus(500, "x".into())));
    let not_found = ExtractError::NotFound;
    let upstream_other = ExtractError::Upstream(Arc::new(Error::Other("x".into())));

    assert!(is_throttle(&http_429));
    assert!(is_throttle(&botguard));
    assert!(is_throttle(&try_again));
    assert!(is_throttle(&ip_ban));
    assert!(is_throttle(&captcha));
    assert!(is_throttle(&no_login));
    assert!(!is_throttle(&http_500));
    assert!(!is_throttle(&not_found));
    assert!(!is_throttle(&upstream_other));
}

/// fix-guest-cutoff: which fetches each throttle stops.
#[test]
fn guest_refusals_stop_guests_and_address_limits_stop_everyone() {
    use crate::rate_limited_extractor::throttle::{ThrottleScope, throttle_scope};
    let refused = |reason: UnavailabilityReason| {
        crate::extract_error::map_error(Error::Extraction(ExtractionError::Unavailable {
            reason,
            msg: "Sign in to confirm you're not a bot".into(),
        }))
    };
    for reason in [
        UnavailabilityReason::IpBan,
        UnavailabilityReason::Captcha,
        UnavailabilityReason::TryAgain,
    ] {
        assert_eq!(
            throttle_scope(&refused(reason)),
            Some(ThrottleScope::Guest),
            "{reason:?}"
        );
    }
    // YouTube's bot-check text without a known reason is one too.
    let text_only = ExtractError::unavailable("Sign in to confirm you're not a bot");
    assert_eq!(throttle_scope(&text_only), Some(ThrottleScope::Guest));
    let http_429 = ExtractError::Upstream(Arc::new(Error::HttpStatus(429, "x".into())));
    assert_eq!(throttle_scope(&http_429), Some(ThrottleScope::All));
    // A video's own refusal is no throttle.
    let private =
        crate::extract_error::map_error(Error::Extraction(ExtractionError::Unavailable {
            reason: UnavailabilityReason::Private,
            msg: "This video is private".into(),
        }));
    assert_eq!(throttle_scope(&private), None);
}
