//! Errors returned by [`Extractor`] implementations.

use std::sync::Arc;

use rustypipe::error::{Error, ExtractionError};
use thiserror::Error;

/// A failure to fetch or convert stream metadata.
///
/// Clonable so that results (and errors) can be shared across concurrent
/// callers; the non-`Clone` rustypipe error is kept behind an [`Arc`].
#[derive(Debug, Clone, Error)]
pub enum ExtractError {
    /// The video does not exist (deleted, censored or invalid ID).
    #[error("video not found")]
    NotFound,

    /// The video exists but cannot be played (private, age-restricted, ...).
    #[error("video unavailable: {reason}")]
    Unavailable {
        /// Upstream explanation of why the video is unavailable.
        reason: String,
    },

    /// A search next-page token is not a valid continuation.
    #[error("invalid search next-page token")]
    BadNextPage,

    /// A channel tab data field is not a valid tab token.
    #[error("invalid tab data")]
    BadTabData,

    /// YouTube is throttling the server (rate limit, bot check or ban).
    #[error("YouTube is rate limiting this server; try again later")]
    Throttled,

    /// The optional botguard sidecar failed (missing binary, crash, bad
    /// output or timeout). SABR degrades to the no-token path with this.
    #[error("botguard: {reason}")]
    Botguard {
        /// What went wrong, without any token material.
        reason: String,
    },

    /// This extractor cannot fetch as a signed-in user
    /// ([`crate::Extractor::streams_with_credentials`] not implemented).
    #[error("this extractor cannot use account credentials")]
    CredentialsUnsupported,

    /// YouTube did not accept the user's account credentials (logged out,
    /// expired or invalid cookie). Never counted as throttling.
    #[error("YouTube did not accept the account credentials")]
    CredentialsRejected,

    /// Any other failure (network, HTTP status, deobfuscation, ...).
    #[error(transparent)]
    Upstream(#[from] Arc<rustypipe::error::Error>),
}

impl ExtractError {
    /// Whether YouTube refused this as a guest: a sign-in, bot-check or
    /// age wall that the user's own login may pass (yt-auth-4). Read from
    /// YouTube's unavailability text, the only form this error keeps.
    #[must_use]
    pub fn is_login_wall(&self) -> bool {
        let Self::Unavailable { reason } = self else {
            return false;
        };
        let reason = reason.to_lowercase();
        LOGIN_WALL_MARKERS
            .iter()
            .any(|marker| reason.contains(marker))
    }

    /// Whether YouTube refused this as age-restricted. rustpiped cannot
    /// play these even signed in (YouTube refuses the SABR stream; see
    /// PLAN.md, Known gaps), so callers show a clear message instead of a
    /// generic failure.
    #[must_use]
    pub fn is_age_restricted(&self) -> bool {
        let Self::Unavailable { reason } = self else {
            return false;
        };
        let reason = reason.to_lowercase();
        AGE_MARKERS.iter().any(|marker| reason.contains(marker))
    }
}

/// Phrases of YouTube's guest refusals (whole phrases: a bare "age" would
/// match "page", a bare "bot" would match "both").
const LOGIN_WALL_MARKERS: [&str; 8] = [
    "sign in",
    "log in",
    "login",
    "not a bot",
    "confirm your age",
    "age-restricted",
    "age restricted",
    "inappropriate for some users",
];

/// Phrases of YouTube's age refusals (a subset of the login-wall phrases).
const AGE_MARKERS: [&str; 4] = [
    "confirm your age",
    "age-restricted",
    "age restricted",
    "inappropriate for some users",
];

/// Maps a rustypipe [`Error`] onto an [`ExtractError`].
pub(crate) fn map_error(error: Error) -> ExtractError {
    match error {
        Error::Extraction(extraction) => match extraction {
            ExtractionError::NotFound { .. } => ExtractError::NotFound,
            ExtractionError::Unavailable { msg, .. } => ExtractError::Unavailable { reason: msg },
            other => ExtractError::Upstream(Arc::new(Error::Extraction(other))),
        },
        other => ExtractError::Upstream(Arc::new(other)),
    }
}

#[cfg(test)]
#[path = "extract_error_tests.rs"]
mod tests;
