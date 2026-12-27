//! An in-memory caching decorator for [`Extractor`].
//!
//! One moka cache per trait method, keyed by the method's arguments:
//! concurrent calls for the same key coalesce into a single upstream
//! call, and errors are never cached. A second "stale" cache per method
//! serves the last good value when the upstream refuses.

mod cache_build;
mod cache_config;
mod cache_keys;
mod cache_layer;
mod cache_store;
mod link_expiry;
mod persistent;
mod playability;
mod stale;

#[cfg(test)]
mod persistent_tests;
#[cfg(test)]
mod tests;

pub use cache_config::CacheConfig;
pub use cache_store::CachedExtractor;
pub use persistent::PersistedEntry;
pub use persistent::PersistentCache;
pub use playability::{Playability, PlayabilityRecorder};

/// Seven-day fallback age for cached rows, in seconds; the same value as
/// `persistent::PERSISTENT_MAX_AGE_SECS`, aliased because that constant is
/// module-private.
pub const PERSISTENT_MAX_AGE_SECS: i64 = persistent::PERSISTENT_MAX_AGE_SECS;
