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
