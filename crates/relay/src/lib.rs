//! SponsorBlock, DeArrow and Return YouTube Dislike relay clients.
//!
//! SponsorBlock and DeArrow are privacy-preserving: only the first 4 hex
//! chars of the SHA-256 of a video id are ever sent to those servers, and
//! their results are kept in moka future caches (TTL 1 h by default);
//! concurrent misses for one key share a single upstream request, and
//! errors are never cached. RYD has no prefix lookup (the full id is
//! sent); its ratings are cached the same way (see [`RydClient`]).

mod alea;
mod config;
mod dearrow;
mod error;
mod hash;
mod http;
mod ryd;
mod sponsorblock;

pub use alea::alea;
pub use config::RelayConfig;
pub use dearrow::DeArrowClient;
pub use error::RelayError;
pub use http::base_client;
pub use ryd::RydClient;
pub use ryd::dislikes_from_rating;
pub use sponsorblock::SponsorBlockClient;
