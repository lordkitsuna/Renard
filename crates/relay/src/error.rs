//! Relay error type.

use thiserror::Error;

/// A relay request failed.
#[derive(Debug, Clone, Error)]
pub enum RelayError {
    /// Every configured server failed (unreachable or non-200) for one video.
    #[error("all SponsorBlock servers are down")]
    AllServersDown,
    /// A server answered but its body was not valid JSON.
    #[error("upstream response was not valid JSON")]
    InvalidJson,
}
