//! SponsorBlock and DeArrow relay clients.
//!
//! Privacy-preserving: only the first 4 hex chars of the SHA-256 of a video
//! id are ever sent to the servers. Results are kept in moka future caches
//! (TTL 1 h); errors are never cached. HTTP routes arrive in 3.11b.

mod alea;
mod config;
mod dearrow;
mod error;
mod hash;
mod sponsorblock;

pub use alea::alea;
pub use config::RelayConfig;
pub use dearrow::DeArrowClient;
pub use error::RelayError;
pub use sponsorblock::SponsorBlockClient;
