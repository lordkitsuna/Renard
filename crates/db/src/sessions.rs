use time::OffsetDateTime;
use uuid::Uuid;

use crate::Db;
use crate::DbError;
use crate::User;

/// A login session: the stored hash of the client's opaque token.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Session {
    pub id: Uuid,
    pub user_id: Uuid,
    pub expires_at: OffsetDateTime,
    pub created_at: OffsetDateTime,
    pub last_used_at: OffsetDateTime,
}

/// One joined row from `sessions JOIN users`, aliased for the session columns.
#[derive(Debug, sqlx::FromRow)]
struct SessionUserRow {
    user_id: Uuid,
    username: String,
    password_hash: String,
    is_admin: bool,
    history_enabled: bool,
    created_at: OffsetDateTime,
    id: Uuid,
    expires_at: OffsetDateTime,
    session_created_at: OffsetDateTime,
    last_used_at: OffsetDateTime,
}

impl Db {
    /// Create a session for `user_id` whose token expires `ttl_secs` seconds
    /// from now (a negative value is already expired).
    pub async fn create_session(
        &self,
        user_id: Uuid,
        token_hash: &[u8],
        ttl_secs: i64,
    ) -> Result<Session, DbError> {
        let query = "INSERT INTO sessions (user_id, token_hash, expires_at) \
                     VALUES ($1, $2, now() + make_interval(secs => $3::double precision)) \
                     RETURNING *";
        sqlx::query_as::<_, Session>(query)
            .bind(user_id)
            .bind(token_hash)
            .bind(ttl_secs)
            .fetch_one(&self.pool)
            .await
            .map_err(Into::into)
    }

    /// The user whose session token hash is `token_hash`, or `None` when the
    /// token is unknown or the session has expired. Also refreshes the
    /// session's `last_used_at`.
    pub async fn session_user(
        &self,
        token_hash: &[u8],
    ) -> Result<Option<(User, Session)>, DbError> {
        let query = "SELECT u.id AS user_id, u.username, u.password_hash, u.is_admin, \
                           u.history_enabled, u.created_at, s.id, s.expires_at, \
                           s.created_at AS session_created_at, s.last_used_at \
                     FROM sessions s JOIN users u ON u.id = s.user_id \
                     WHERE s.token_hash = $1 AND s.expires_at > now()";
        let Some(row) = sqlx::query_as::<_, SessionUserRow>(query)
            .bind(token_hash)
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
            created_at: row.created_at,
        };
        let session = Session {
            id: row.id,
            user_id: row.user_id,
            expires_at: row.expires_at,
            created_at: row.session_created_at,
            last_used_at: row.last_used_at,
        };
        sqlx::query("UPDATE sessions SET last_used_at = now() WHERE id = $1")
            .bind(session.id)
            .execute(&self.pool)
            .await?;
        Ok(Some((user, session)))
    }

    /// Delete the session with this token hash. `true` when a row was removed.
    pub async fn delete_session(&self, token_hash: &[u8]) -> Result<bool, DbError> {
        let result = sqlx::query("DELETE FROM sessions WHERE token_hash = $1")
            .bind(token_hash)
            .execute(&self.pool)
            .await?;
        Ok(result.rows_affected() > 0)
    }

    /// Delete all of a user's sessions, returning how many were removed.
    pub async fn delete_user_sessions(&self, user_id: Uuid) -> Result<u64, DbError> {
        let result = sqlx::query("DELETE FROM sessions WHERE user_id = $1")
            .bind(user_id)
            .execute(&self.pool)
            .await?;
        Ok(result.rows_affected())
    }

    /// Delete all expired sessions, returning how many were removed.
    pub async fn delete_expired_sessions(&self) -> Result<u64, DbError> {
        let result = sqlx::query("DELETE FROM sessions WHERE expires_at <= now()")
            .execute(&self.pool)
            .await?;
        Ok(result.rows_affected())
    }

    /// Delete the user's oldest sessions beyond [`MAX_USER_SESSIONS`],
    /// returning how many were removed.
    pub async fn delete_user_sessions_beyond_cap(&self, user_id: Uuid) -> Result<u64, DbError> {
        let query = "DELETE FROM sessions WHERE id IN (\
                     SELECT id FROM sessions WHERE user_id = $1 \
                     ORDER BY created_at DESC, id DESC OFFSET $2)";
        let result = sqlx::query(query)
            .bind(user_id)
            .bind(MAX_USER_SESSIONS)
            .execute(&self.pool)
            .await?;
        Ok(result.rows_affected())
    }
}

/// The maximum number of sessions kept per user: when a new session is
/// created, the oldest ones beyond this cap are deleted.
pub const MAX_USER_SESSIONS: i64 = 50;

#[cfg(test)]
#[path = "sessions_tests.rs"]
mod tests;
