//! Building the per-method moka caches of [`super::CachedExtractor`].

use std::cmp::Eq;
use std::hash::Hash;
use std::time::Duration;

use moka::future::Cache;

/// Builds a moka cache with the given TTL and maximum capacity.
pub(super) fn build_cache<K, V>(ttl: Duration, max: u64) -> Cache<K, V>
where
    K: Hash + Eq + Send + Sync + 'static,
    V: Clone + Send + Sync + 'static,
{
    Cache::builder().max_capacity(max).time_to_live(ttl).build()
}
