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
mod stale;

#[cfg(test)]
mod tests;

pub use cache_config::CacheConfig;
pub use cache_store::CachedExtractor;
