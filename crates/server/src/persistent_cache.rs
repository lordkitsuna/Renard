//! The Postgres-backed second-level cache behind [`CachedExtractor`].

use std::future::Future;
use std::pin::Pin;

use serde_json::Value;

use db::Db;

/// A second-level cache over the `metadata_cache` table. Every failure
/// (timeout, database error) is swallowed: `get` returns `None` and `put`
/// returns `()`, so the database can never fail or slow a request.
#[derive(Clone)]
pub struct PersistentCache {
    db: Db,
}

impl PersistentCache {
    /// Wraps `db` as a second-level cache.
    #[must_use]
    pub fn new(db: Db) -> Self {
        Self { db }
    }
}

impl extractor::PersistentCache for PersistentCache {
    fn get<'a>(
        &'a self,
        kind: &'a str,
        key: &'a str,
    ) -> Pin<Box<dyn Future<Output = Option<extractor::PersistedEntry>> + Send + 'a>> {
        Box::pin(async move {
            let Ok(Some(row)) = self.db.get_cached_metadata(kind, key).await else {
                return None;
            };
            Some(extractor::PersistedEntry {
                payload: row.payload,
                age_secs: row.age_secs,
            })
        })
    }

    fn put<'a>(
        &'a self,
        kind: &'a str,
        key: &'a str,
        payload: &'a Value,
    ) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>> {
        Box::pin(async move {
            let _ = self.db.put_cached_metadata(kind, key, payload).await;
        })
    }
}
