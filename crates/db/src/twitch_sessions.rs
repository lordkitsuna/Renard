//! The per-user Twitch session token for ad-free viewing (twitch-adfree-1):
//! one row per user, the token stored as an encrypted envelope
//! ([`crate::token_crypto`]) bound to the owning user id, plus the Twitch
//! login it belonged to. Storing a new token replaces the old one;
//! removing it deletes the row.

use std::fmt;

use sqlx::FromRow;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Db;
use crate::DbError;
use crate::TokenKey;
use crate::token_crypto;

/// Everything about a stored token that is safe to show its owner.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct TwitchSession {
    /// The owning rustpiped user.
    pub user_id: Uuid,
    /// The Twitch login the token belonged to when stored.
    pub login: String,
    /// When the token was last stored.
    pub updated_at: OffsetDateTime,
}

/// A decrypted session token. No `Debug` of the value and no `Display`: it
/// leaves this type only through [`TwitchSessionToken::expose`].
pub struct TwitchSessionToken(String);

impl TwitchSessionToken {
    /// The raw token. Never log or echo it.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for TwitchSessionToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TwitchSessionToken")
            .field("len", &self.0.len())
            .finish()
    }
}

/// The envelope context: binds a blob to its owner's row.
fn context(user_id: Uuid) -> Vec<u8> {
    let mut context = b"twitch-session:".to_vec();
    context.extend_from_slice(user_id.as_bytes());
    context
}

impl Db {
    /// Stores (or replaces) the user's Twitch session token, sealed with
    /// `key` bound to `user_id`, with the Twitch `login` it belongs to.
    pub async fn upsert_twitch_session(
        &self,
        key: &TokenKey,
        user_id: Uuid,
        token: &str,
        login: &str,
    ) -> Result<TwitchSession, DbError> {
        let blob = token_crypto::encrypt_bound(key, token.as_bytes(), &context(user_id))
            .map_err(|_| DbError::SecretSeal)?;
        let row = sqlx::query_as::<_, TwitchSession>(
            "INSERT INTO twitch_sessions (user_id, token_blob, login, updated_at) \
             VALUES ($1, $2, $3, now()) \
             ON CONFLICT (user_id) DO UPDATE SET \
                token_blob = EXCLUDED.token_blob, \
                login = EXCLUDED.login, \
                updated_at = now() \
             RETURNING user_id, login, updated_at",
        )
        .bind(user_id)
        .bind(&blob)
        .bind(login)
        .fetch_one(&self.pool)
        .await?;
        Ok(row)
    }

    /// The user's stored-token status, without the token.
    pub async fn twitch_session(&self, user_id: Uuid) -> Result<Option<TwitchSession>, DbError> {
        Ok(sqlx::query_as::<_, TwitchSession>(
            "SELECT user_id, login, updated_at FROM twitch_sessions WHERE user_id = $1",
        )
        .bind(user_id)
        .fetch_optional(&self.pool)
        .await?)
    }

    /// The user's decrypted token, for a playback request made as them.
    ///
    /// # Errors
    /// [`DbError::SecretSeal`] when the envelope does not open (another
    /// instance key, a tampered row, or a blob from another user's row).
    pub async fn twitch_session_token(
        &self,
        key: &TokenKey,
        user_id: Uuid,
    ) -> Result<Option<TwitchSessionToken>, DbError> {
        let Some(blob) = sqlx::query_scalar::<_, Vec<u8>>(
            "SELECT token_blob FROM twitch_sessions WHERE user_id = $1",
        )
        .bind(user_id)
        .fetch_optional(&self.pool)
        .await?
        else {
            return Ok(None);
        };
        let bytes = token_crypto::decrypt_bound(key, &blob, &context(user_id))
            .map_err(|_| DbError::SecretSeal)?;
        let token = String::from_utf8(bytes).map_err(|_| DbError::SecretSeal)?;
        Ok(Some(TwitchSessionToken(token)))
    }

    /// Removes the stored token (idempotent).
    pub async fn delete_twitch_session(&self, user_id: Uuid) -> Result<(), DbError> {
        sqlx::query("DELETE FROM twitch_sessions WHERE user_id = $1")
            .bind(user_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "twitch_sessions_tests.rs"]
mod tests;
