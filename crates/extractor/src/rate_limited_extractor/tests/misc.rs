use super::*;

#[test]
fn is_throttle_recognizes_rate_limit_and_ban_errors() {
    let http_429 = ExtractError::Upstream(Arc::new(Error::HttpStatus(429, "x".into())));
    let botguard = ExtractError::Upstream(Arc::new(Error::Extraction(ExtractionError::Botguard(
        "x".into(),
    ))));
    let unavailable = |reason: UnavailabilityReason| {
        ExtractError::Upstream(Arc::new(Error::Extraction(ExtractionError::Unavailable {
            reason,
            msg: "x".into(),
        })))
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
