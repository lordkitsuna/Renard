//! The durable metadata cache: a second-level Postgres cache for
//! stream, channel and playlist metadata fetched upstream.

use serde_json::Value;
use sqlx::FromRow;

use crate::Db;
use crate::DbError;

/// A cached payload and its age in whole seconds (never negative).
#[derive(Debug, Clone, PartialEq, FromRow)]
pub struct CachedMetadata {
    /// The cached JSON payload.
    pub payload: Value,
    /// Seconds since the payload was fetched.
    pub age_secs: i64,
}

impl Db {
    /// The cached payload for the given kind and key; `None` when
    /// nothing is cached.
    pub async fn get_cached_metadata(
        &self,
        kind: &str,
        cache_key: &str,
    ) -> Result<Option<CachedMetadata>, DbError> {
        let row: Option<(Value, i64)> = sqlx::query_as(
            "SELECT payload, GREATEST(0, EXTRACT(EPOCH FROM (now() - fetched_at))::bigint) \
             FROM metadata_cache \
             WHERE service = 'youtube' AND kind = $1 AND cache_key = $2",
        )
        .bind(kind)
        .bind(cache_key)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(|(payload, age_secs)| CachedMetadata { payload, age_secs }))
    }

    /// Store or replace the cached payload, refreshing its timestamp.
    pub async fn put_cached_metadata(
        &self,
        kind: &str,
        cache_key: &str,
        payload: &Value,
    ) -> Result<(), DbError> {
        sqlx::query(
            "INSERT INTO metadata_cache (service, kind, cache_key, payload) \
             VALUES ('youtube', $1, $2, $3) \
             ON CONFLICT (service, kind, cache_key) DO UPDATE SET \
              payload = EXCLUDED.payload, fetched_at = now()",
        )
        .bind(kind)
        .bind(cache_key)
        .bind(payload)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Delete the cached payload; `true` when a row was removed.
    pub async fn delete_cached_metadata(
        &self,
        kind: &str,
        cache_key: &str,
    ) -> Result<bool, DbError> {
        let result = sqlx::query(
            "DELETE FROM metadata_cache \
             WHERE service = 'youtube' AND kind = $1 AND cache_key = $2",
        )
        .bind(kind)
        .bind(cache_key)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() > 0)
    }

    /// Delete rows fetched more than `max_age_secs` ago; the number of
    /// rows removed. A non-positive age removes nothing.
    pub async fn delete_cached_metadata_older_than(
        &self,
        max_age_secs: i64,
    ) -> Result<u64, DbError> {
        if max_age_secs <= 0 {
            return Ok(0);
        }
        let result = sqlx::query(
            "DELETE FROM metadata_cache \
             WHERE service = 'youtube' AND fetched_at < now() - ($1 * interval '1 second')",
        )
        .bind(max_age_secs)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected())
    }
}

#[cfg(test)]
#[path = "metadata_cache_tests.rs"]
mod tests;
