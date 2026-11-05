//! An in-memory caching decorator for [`Extractor`].
//!
//! One moka cache per trait method, keyed by the method's arguments:
//! concurrent calls for the same key coalesce into a single upstream
//! call, and errors are never cached.

mod cache_config;
mod cache_keys;
mod cache_layer;

#[cfg(test)]
mod tests;

pub use cache_config::CacheConfig;
pub use cache_layer::CachedExtractor;
