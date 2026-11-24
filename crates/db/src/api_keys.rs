//! Storage for per-user API keys: rows are created from a key hash and
//! looked up by it, the last-used stamp is written at most once per minute
//! per key, and keys are revoked by their owner.

use sqlx::FromRow;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Db;
use crate::DbError;
use crate::User;

/// A stored API key. The key hash is deliberately not a field: list and
/// create answers must never carry it out of this module.
#[derive(Debug, Clone, FromRow)]
pub struct ApiKey {
    /// The row id; also the identity of the key's rate-limit bucket.
    pub id: i64,
    /// The owning user.
    pub user_id: Uuid,
    /// The display name the owner gave the key.
    pub name: String,
    /// The first characters of the key, for display only.
    pub prefix: String,
    /// When the key was created.
    pub created_at: OffsetDateTime,
    /// When the key last authenticated a request, if ever.
    pub last_used_at: Option<OffsetDateTime>,
}

/// One joined row from `api_keys JOIN users`, aliased for the key columns.
#[derive(Debug, sqlx::FromRow)]
struct ApiKeyUserRow {
    user_id: Uuid,
    username: String,
    password_hash: String,
    is_admin: bool,
    history_enabled: bool,
    user_created_at: OffsetDateTime,
    id: i64,
    name: String,
    prefix: String,
    created_at: OffsetDateTime,
    last_used_at: Option<OffsetDateTime>,
}

impl Db {
    /// Store a new API key for the user. `key_hash` is the sha256 of the
    /// full key; only the hash is ever stored.
    pub async fn create_api_key(
        &self,
        user_id: Uuid,
        name: &str,
        key_hash: &[u8],
        prefix: &str,
    ) -> Result<ApiKey, DbError> {
        let row = sqlx::query_as::<_, ApiKey>(
            "INSERT INTO api_keys (user_id, name, key_hash, prefix) \
             VALUES ($1, $2, $3, $4) \
             RETURNING id, user_id, name, prefix, created_at, last_used_at",
        )
        .bind(user_id)
        .bind(name)
        .bind(key_hash)
        .bind(prefix)
        .fetch_one(&self.pool)
        .await?;
        Ok(row)
    }

    /// The key whose hash is `key_hash`, with its owning user; `None` when
    /// the key is unknown or revoked.
    pub async fn api_key_user_by_hash(
        &self,
        key_hash: &[u8],
    ) -> Result<Option<(User, ApiKey)>, DbError> {
        let query = "SELECT u.id AS user_id, u.username, u.password_hash, u.is_admin, \
                           u.history_enabled, u.created_at AS user_created_at, \
                           k.id, k.name, k.prefix, k.created_at, k.last_used_at \
                    FROM api_keys k JOIN users u ON u.id = k.user_id \
                    WHERE k.key_hash = $1";
        let Some(row) = sqlx::query_as::<_, ApiKeyUserRow>(query)
            .bind(key_hash)
            .fetch_optional(&self.pool)
            .await?
        else {
            return Ok(None);
        };
        let user = User {
            id: row.user_id,
            username: row.username,
            password_hash: row.password_hash,
            is_admin: row.is_admin,
            history_enabled: row.history_enabled,
            created_at: row.user_created_at,
        };
        let api_key = ApiKey {
            id: row.id,
            user_id: row.user_id,
            name: row.name,
            prefix: row.prefix,
            created_at: row.created_at,
            last_used_at: row.last_used_at,
        };
        Ok(Some((user, api_key)))
    }

    /// Stamp the key as used now, but at most once per minute: a request
    /// with a key stamped less than a minute ago is a no-op.
    pub async fn touch_api_key(&self, id: i64) -> Result<(), DbError> {
        sqlx::query(
            "UPDATE api_keys SET last_used_at = now() \
             WHERE id = $1 \
               AND (last_used_at IS NULL OR last_used_at < now() - interval '60 seconds')",
        )
        .bind(id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// The user's keys, newest first.
    pub async fn list_api_keys(&self, user_id: Uuid) -> Result<Vec<ApiKey>, DbError> {
        let rows = sqlx::query_as::<_, ApiKey>(
            "SELECT id, user_id, name, prefix, created_at, last_used_at \
             FROM api_keys WHERE user_id = $1 \
             ORDER BY created_at DESC, id DESC",
        )
        .bind(user_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }

    /// How many keys the user has.
    pub async fn count_api_keys(&self, user_id: Uuid) -> Result<i64, DbError> {
        let count: i64 =
            sqlx::query_scalar("SELECT count(*)::bigint FROM api_keys WHERE user_id = $1")
                .bind(user_id)
                .fetch_one(&self.pool)
                .await?;
        Ok(count)
    }

    /// Revoke the user's own key with this id; false when no such key of
    /// this user existed (unknown id, or another user's key).
    pub async fn delete_api_key(&self, user_id: Uuid, id: i64) -> Result<bool, DbError> {
        let result = sqlx::query("DELETE FROM api_keys WHERE user_id = $1 AND id = $2")
            .bind(user_id)
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(result.rows_affected() == 1)
    }
}

#[cfg(test)]
#[path = "api_keys_tests.rs"]
mod tests;
