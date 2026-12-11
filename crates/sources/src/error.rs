//! Errors returned by [`Source`](crate::Source) implementations.

use extractor::ExtractError;
use thiserror::Error;

/// A failure to fetch or convert from any source.
///
/// Deliberately service-agnostic: a feed or UI can match on the same set of
/// outcomes whether the item came from YouTube or Twitch.
#[derive(Debug, Error)]
pub enum SourceError {
    /// The requested item or channel does not exist.
    #[error("item not found")]
    NotFound,

    /// The item exists but cannot be played or read.
    #[error("unavailable: {reason}")]
    Unavailable {
        /// Explanation of why the item is unavailable.
        reason: String,
    },

    /// The source is rate limiting the server; retry later.
    #[error("source is throttling the server; try again later")]
    Throttled,

    /// Any other failure (network, HTTP status, conversion, ...).
    #[error("{0}")]
    Other(String),
}

/// Maps an [`ExtractError`] onto a [`SourceError`].
impl From<ExtractError> for SourceError {
    fn from(err: ExtractError) -> Self {
        match err {
            ExtractError::NotFound => SourceError::NotFound,
            ExtractError::Unavailable { reason, .. } => SourceError::Unavailable { reason },
            ExtractError::Throttled => SourceError::Throttled,
            _ => SourceError::Other(err.to_string()),
        }
    }
}
