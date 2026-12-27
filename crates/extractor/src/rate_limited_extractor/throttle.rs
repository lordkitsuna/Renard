//! Detection of the upstream errors that mean "YouTube is throttling us".

use crate::extract_error::{ExtractError, UnavailableKind};

use rustypipe::error::{AuthError, Error, ExtractionError};

/// Which fetches a throttle error stops.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ThrottleScope {
    /// Every fetch, signed-in ones included: the address itself is being
    /// limited (HTTP 429, a botguard failure, a login requirement).
    All,
    /// Guest fetches only (fix-guest-cutoff): YouTube refused this
    /// server's guests for now ("confirm you're not a bot", a captcha,
    /// "try again later"), which a viewer's own login usually passes.
    Guest,
}

/// Whether `error` means YouTube is throttling the server, and for whom.
/// A refusal reaches here as [`ExtractError::Unavailable`]: `map_error`
/// turns rustypipe's IP-ban, captcha and try-again reasons into
/// [`UnavailableKind::Refused`]. That shape used to be missed (the check
/// looked for rustypipe's error, which never gets this far), so a bot
/// check never opened the breaker.
pub(crate) fn throttle_scope(error: &ExtractError) -> Option<ThrottleScope> {
    match error {
        ExtractError::Upstream(source) => matches!(
            &**source,
            Error::HttpStatus(429, _)
                | Error::Extraction(ExtractionError::Botguard(_))
                | Error::Auth(AuthError::NoLogin)
        )
        .then_some(ThrottleScope::All),
        ExtractError::Unavailable {
            kind: UnavailableKind::Refused,
            ..
        } => Some(ThrottleScope::Guest),
        ExtractError::Unavailable { .. } if error.is_bot_check() => Some(ThrottleScope::Guest),
        _ => None,
    }
}

/// Whether `error` means YouTube is throttling the server at all.
#[cfg(test)]
pub(crate) fn is_throttle(error: &ExtractError) -> bool {
    throttle_scope(error).is_some()
}
