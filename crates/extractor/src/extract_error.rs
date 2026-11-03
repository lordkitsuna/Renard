//! Errors returned by [`Extractor`] implementations.

use thiserror::Error;

/// A failure to fetch or convert stream metadata.
#[derive(Debug, Error)]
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

    /// Any other failure (network, HTTP status, deobfuscation, ...).
    #[error(transparent)]
    Upstream(#[from] rustypipe::error::Error),
}
