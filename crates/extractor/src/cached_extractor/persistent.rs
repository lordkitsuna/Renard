//! An optional second cache level behind the in-memory caches.
//!
//! Four methods only (`streams`, `channel`, `channel_by_name`, `playlist`)
//! consult it: on an in-memory miss a row younger than the method's fresh
//! TTL is served; when the upstream refuses and the stale cache is empty, a
//! row younger than [`PERSISTENT_MAX_AGE_SECS`] is served instead. Every
//! failure (timeout, database error, corrupt row) is swallowed and treated
//! as a miss, so the persistent level can never fail or slow a request
//! beyond [`L2_READ_TIMEOUT`] / [`L2_WRITE_TIMEOUT`].

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::extract_error::ExtractError;

/// The `metadata_cache` kind of `streams` rows.
pub(super) const KIND_STREAM: &str = "stream";
/// The `metadata_cache` kind of `channel` rows.
pub(super) const KIND_CHANNEL: &str = "channel";
/// The `metadata_cache` kind of `channel_by_name` rows.
pub(super) const KIND_CHANNEL_BY_NAME: &str = "channel_by_name";
/// The `metadata_cache` kind of `playlist` rows.
pub(super) const KIND_PLAYLIST: &str = "playlist";

/// The oldest row still eligible as a stale fallback (7 days).
pub(super) const PERSISTENT_MAX_AGE_SECS: i64 = 604_800;

/// How long a read from the persistent level may take.
pub(super) const L2_READ_TIMEOUT: Duration = Duration::from_millis(500);
/// How long the fire-and-forget write may take.
pub(super) const L2_WRITE_TIMEOUT: Duration = Duration::from_secs(2);

/// A row read from the persistent level.
#[derive(Debug, Clone)]
pub struct PersistedEntry {
    /// The cached JSON payload.
    pub payload: Value,
    /// Seconds since the payload was fetched.
    pub age_secs: i64,
}

/// A second-level cache behind the in-memory caches.
///
/// Implementations must swallow every failure: `get` returns `None` and
/// `put` returns `()` on a timeout, database error or corrupt row. The
/// persistent level must never be able to fail or slow a request.
pub trait PersistentCache: Send + Sync {
    /// Returns the row stored under `kind`/`key`, if any.
    fn get<'a>(
        &'a self,
        kind: &'a str,
        key: &'a str,
    ) -> Pin<Box<dyn Future<Output = Option<PersistedEntry>> + Send + 'a>>;

    /// Stores `payload` under `kind`/`key`, replacing any existing row.
    fn put<'a>(
        &'a self,
        kind: &'a str,
        key: &'a str,
        payload: &'a Value,
    ) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>>;
}

/// Steps b+c: on an in-memory miss, first try a persistent row younger
/// than the method's fresh `fresh_ttl`; on a miss call `fetch` and, on
/// success, persist the value in a fire-and-forget task the caller never
/// waits for.
pub(super) async fn fetch_with_persistent<V, F>(
    persistent: Option<&Arc<dyn PersistentCache>>,
    kind: &str,
    key: &str,
    fresh_ttl: Duration,
    fetch: F,
) -> Result<V, ExtractError>
where
    V: Serialize + DeserializeOwned + Clone + Send + Sync + 'static,
    F: Future<Output = Result<V, ExtractError>> + Send,
{
    if let Some(persistent) = persistent
        && let Some(value) = load_fresh(persistent, kind, key, fresh_ttl).await
    {
        return Ok(value);
    }
    let result = fetch.await;
    if let (Some(persistent), Ok(value)) = (persistent, &result) {
        persist(persistent, kind, key, value);
    }
    result
}

/// Step d: when the whole fetch-or-stale failed with a stale-eligible
/// error and the stale cache was also empty, serve a persistent row that
/// is at most [`PERSISTENT_MAX_AGE_SECS`] old. The value is never inserted
/// into the in-memory caches.
pub(super) async fn fallback_or_error<V>(
    result: Result<V, ExtractError>,
    persistent: Option<&Arc<dyn PersistentCache>>,
    kind: &str,
    key: &str,
) -> Result<V, ExtractError>
where
    V: DeserializeOwned,
{
    fallback_where(result, persistent, kind, key, |_| true).await
}

/// [`fallback_or_error`] serving only a row that `usable` accepts
/// (fix-stream-age: a streams row whose media links are still alive).
pub(super) async fn fallback_where<V>(
    result: Result<V, ExtractError>,
    persistent: Option<&Arc<dyn PersistentCache>>,
    kind: &str,
    key: &str,
    usable: impl Fn(&V) -> bool,
) -> Result<V, ExtractError>
where
    V: DeserializeOwned,
{
    if let Err(error) = &result
        && super::stale::is_stale_eligible(error)
        && let Some(persistent) = persistent
        && let Some(value) = load_stale_fallback(persistent, kind, key).await
        && usable(&value)
    {
        return Ok(value);
    }
    result
}

/// A persistent row that deserializes and is younger than `fresh_ttl`.
async fn load_fresh<V: DeserializeOwned>(
    persistent: &Arc<dyn PersistentCache>,
    kind: &str,
    key: &str,
    fresh_ttl: Duration,
) -> Option<V> {
    let max_age = fresh_ttl.as_secs() as i64;
    let entry = tokio::time::timeout(L2_READ_TIMEOUT, persistent.get(kind, key))
        .await
        .ok()??;
    if entry.age_secs < max_age {
        serde_json::from_value(entry.payload).ok()
    } else {
        None
    }
}

/// A persistent row that deserializes and is at most
/// [`PERSISTENT_MAX_AGE_SECS`] old.
async fn load_stale_fallback<V: DeserializeOwned>(
    persistent: &Arc<dyn PersistentCache>,
    kind: &str,
    key: &str,
) -> Option<V> {
    let entry = tokio::time::timeout(L2_READ_TIMEOUT, persistent.get(kind, key))
        .await
        .ok()??;
    if entry.age_secs <= PERSISTENT_MAX_AGE_SECS {
        serde_json::from_value(entry.payload).ok()
    } else {
        None
    }
}

/// Serializes `value` and stores it in a spawned task bounded by
/// [`L2_WRITE_TIMEOUT`]; failures are swallowed silently.
pub(super) fn persist<V: Serialize>(
    persistent: &Arc<dyn PersistentCache>,
    kind: &str,
    key: &str,
    value: &V,
) {
    // The cache form keeps the display-only fields the Piped JSON skips.
    let Ok(payload) = model::in_cache_form(|| serde_json::to_value(value)) else {
        return;
    };
    let persistent = persistent.clone();
    let kind = kind.to_owned();
    let key = key.to_owned();
    tokio::spawn(async move {
        let _ = tokio::time::timeout(L2_WRITE_TIMEOUT, persistent.put(&kind, &key, &payload)).await;
    });
}
