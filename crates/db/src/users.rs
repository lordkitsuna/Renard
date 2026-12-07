use time::OffsetDateTime;
use uuid::Uuid;

use crate::Db;
use crate::DbError;

/// A registered account.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct User {
    pub id: Uuid,
    pub username: String,
    pub password_hash: String,
    pub is_admin: bool,
    pub history_enabled: bool,
    pub created_at: OffsetDateTime,
}

impl Db {
    /// Create an account. Fails with [`DbError::UsernameTaken`] when the
    /// username is already registered (case-insensitive).
    pub async fn create_user(
        &self,
        username: &str,
        password_hash: &str,
        is_admin: bool,
    ) -> Result<User, DbError> {
        let query = "INSERT INTO users (username, password_hash, is_admin) \
                     VALUES ($1, $2, $3) RETURNING *";
        let result = sqlx::query_as::<_, User>(query)
            .bind(username)
            .bind(password_hash)
            .bind(is_admin)
            .fetch_one(&self.pool)
            .await;
        match result {
            Ok(user) => Ok(user),
            Err(sqlx::Error::Database(detail)) if detail.is_unique_violation() => {
                Err(DbError::UsernameTaken)
            }
            Err(error) => Err(error.into()),
        }
    }

    /// Look up an account by username, case-insensitively.
    pub async fn user_by_username(&self, username: &str) -> Result<Option<User>, DbError> {
        let user =
            sqlx::query_as::<_, User>("SELECT * FROM users WHERE lower(username) = lower($1)")
                .bind(username)
                .fetch_optional(&self.pool)
                .await?;
        Ok(user)
    }

    /// Look up an account by id.
    pub async fn user_by_id(&self, id: Uuid) -> Result<Option<User>, DbError> {
        let user = sqlx::query_as::<_, User>("SELECT * FROM users WHERE id = $1")
            .bind(id)
            .fetch_optional(&self.pool)
            .await?;
        Ok(user)
    }

    /// The number of registered accounts.
    pub async fn user_count(&self) -> Result<i64, DbError> {
        let row: (i64,) = sqlx::query_as("SELECT count(*) FROM users")
            .fetch_one(&self.pool)
            .await?;
        Ok(row.0)
    }

    /// Turn per-user watch-history storage on or off.
    pub async fn set_history_enabled(&self, user_id: Uuid, enabled: bool) -> Result<(), DbError> {
        sqlx::query("UPDATE users SET history_enabled = $2 WHERE id = $1")
            .bind(user_id)
            .bind(enabled)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Delete the account with this id; its sessions are removed by cascade.
    /// `true` when a row was deleted.
    /// The moment the user last opened the web feed page, if ever.
    pub async fn feed_seen_at(&self, user_id: Uuid) -> Result<Option<OffsetDateTime>, DbError> {
        let seen = sqlx::query_scalar::<_, Option<OffsetDateTime>>(
            "SELECT last_feed_seen_at FROM users WHERE id = $1",
        )
        .bind(user_id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(seen.flatten())
    }

    /// Record that the user opened the web feed page now.
    pub async fn touch_feed_seen(&self, user_id: Uuid) -> Result<(), DbError> {
        sqlx::query("UPDATE users SET last_feed_seen_at = now() WHERE id = $1")
            .bind(user_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn delete_user(&self, user_id: Uuid) -> Result<bool, DbError> {
        let result = sqlx::query("DELETE FROM users WHERE id = $1")
            .bind(user_id)
            .execute(&self.pool)
            .await?;
        Ok(result.rows_affected() > 0)
    }
}

#[cfg(test)]
#[path = "users_tests.rs"]
mod tests;
