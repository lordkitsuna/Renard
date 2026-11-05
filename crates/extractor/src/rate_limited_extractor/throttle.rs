//! Detection of the upstream errors that mean "YouTube is throttling us".

use crate::extract_error::ExtractError;

use rustypipe::error::{AuthError, Error, ExtractionError, UnavailabilityReason};

/// Whether `error` means YouTube is throttling the server: an HTTP 429, a
/// bot check (Botguard token or ReCaptcha), a "sign in to confirm" IP ban,
/// a temporary rate limit, or a login requirement.
pub(crate) fn is_throttle(error: &ExtractError) -> bool {
    match error {
        ExtractError::Upstream(source) => matches!(
            &**source,
            Error::HttpStatus(429, _)
                | Error::Extraction(
                    ExtractionError::Botguard(_)
                        | ExtractionError::Unavailable {
                            reason: UnavailabilityReason::TryAgain
                                | UnavailabilityReason::IpBan
                                | UnavailabilityReason::Captcha,
                            ..
                        }
                )
                | Error::Auth(AuthError::NoLogin)
        ),
        _ => false,
    }
}
