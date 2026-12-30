//! Stale-if-error: serve the last good value when the upstream refuses.

use std::cmp::Eq;
use std::future::Future;
use std::hash::Hash;

use moka::future::Cache;

use crate::extract_error::ExtractError;
use crate::extract_error::UnavailableKind;

/// Fetches `key` through the `fresh` cache and keeps every success in the
/// `stale` cache; when the fetch fails with a throttle or upstream error,
/// the last good value is returned instead of failing. Any other error is
/// returned unchanged and never replaced by a stale value.
pub(super) async fn fetch_or_stale<K, V, F>(
    fresh: &Cache<K, V>,
    stale: &Cache<K, V>,
    key: K,
    fetch: F,
) -> Result<V, ExtractError>
where
    K: Hash + Eq + Clone + Send + Sync + 'static,
    V: Clone + Send + Sync + 'static,
    F: Future<Output = Result<V, ExtractError>> + Send,
{
    // A hit is not a new fetch: re-inserting it into `stale` would restart
    // the stale TTL on every hit, so a value could outlive it by up to a
    // fresh TTL (fix-stream-age). Only a fetched value is "last good".
    if let Some(value) = fresh.get(&key).await {
        return Ok(value);
    }
    match fresh.try_get_with(key.clone(), fetch).await {
        Ok(value) => {
            stale.insert(key, value.clone()).await;
            Ok(value)
        }
        Err(error) => {
            let error = (*error).clone();
            if is_stale_eligible(&error)
                && let Some(value) = stale.get(&key).await
            {
                return Ok(value);
            }
            Err(error)
        }
    }
}

/// Whether a stale value is preferable to failing with `error`: only when
/// the upstream refused (rate limit, circuit breaker, upstream error, or
/// YouTube's refusal of this server's address: a bot check, captcha or
/// "try again later", which says nothing about the content), never for
/// "not found", a lasting unavailability or invalid-input errors.
pub(super) fn is_stale_eligible(error: &ExtractError) -> bool {
    match error {
        ExtractError::Upstream(_) | ExtractError::Throttled => true,
        ExtractError::Unavailable {
            kind: UnavailableKind::Refused,
            ..
        } => true,
        ExtractError::Unavailable { .. } => error.is_bot_check(),
        _ => false,
    }
}
