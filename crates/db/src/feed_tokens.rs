//! Storage for the read-only feed tokens (one per user): a token is stored
//! as its hash, replaced by a new one, looked up by its hash for
//! `GET /feed/rss`, and removed by its owner.

use time::OffsetDateTime;
use uuid::Uuid;

use crate::Db;
use crate::DbError;
use crate::User;

impl Db {
    /// Store `token_hash` as the user's feed token, replacing the one they
    /// had; the new token's creation time.
    pub async fn set_feed_token(
        &self,
        user_id: Uuid,
        token_hash: &[u8],
    ) -> Result<OffsetDateTime, DbError> {
        let created: OffsetDateTime = sqlx::query_scalar(
            "INSERT INTO feed_tokens (user_id, token_hash) VALUES ($1, $2) \
             ON CONFLICT (user_id) DO UPDATE \
                 SET token_hash = EXCLUDED.token_hash, created_at = now() \
             RETURNING created_at",
        )
        .bind(user_id)
        .bind(token_hash)
        .fetch_one(&self.pool)
        .await?;
        Ok(created)
    }

    /// When the user's feed token was made; `None` without one.
    pub async fn feed_token_created(
        &self,
        user_id: Uuid,
    ) -> Result<Option<OffsetDateTime>, DbError> {
        let created: Option<OffsetDateTime> =
            sqlx::query_scalar("SELECT created_at FROM feed_tokens WHERE user_id = $1")
                .bind(user_id)
                .fetch_optional(&self.pool)
                .await?;
        Ok(created)
    }

    /// The user whose feed token hashes to `token_hash`; `None` for an
    /// unknown or replaced token.
    pub async fn feed_token_user(&self, token_hash: &[u8]) -> Result<Option<User>, DbError> {
        let user = sqlx::query_as::<_, User>(
            "SELECT u.* FROM feed_tokens t JOIN users u ON u.id = t.user_id \
             WHERE t.token_hash = $1",
        )
        .bind(token_hash)
        .fetch_optional(&self.pool)
        .await?;
        Ok(user)
    }

    /// Remove the user's feed token; false when they had none.
    pub async fn delete_feed_token(&self, user_id: Uuid) -> Result<bool, DbError> {
        let result = sqlx::query("DELETE FROM feed_tokens WHERE user_id = $1")
            .bind(user_id)
            .execute(&self.pool)
            .await?;
        Ok(result.rows_affected() == 1)
    }
}

#[cfg(test)]
#[path = "feed_tokens_tests.rs"]
mod tests;
