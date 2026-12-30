//! The per-user linked Twitch account: one row per user, tokens stored as
//! encrypted envelopes ([`crate::token_crypto`]) so the database never
//! holds a plaintext token. Linking replaces any previous account (a user
//! has exactly one); unlinking deletes the row.

use sqlx::FromRow;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Db;
use crate::DbError;
use crate::TokenKey;
use crate::token_crypto;

/// The public half of a linked account: everything safe to return to the
/// user. The token envelopes are deliberately not fields.
#[derive(Debug, Clone, FromRow)]
pub struct TwitchAccount {
    /// The owning Renard user.
    pub user_id: Uuid,
    /// The Twitch user id (the `sub` of the token).
    pub twitch_user_id: String,
    /// The Twitch login.
    pub login: String,
    /// The Twitch display name.
    pub display_name: String,
    /// The granted scopes, space-joined as Twitch reports them.
    pub scopes: String,
    /// When the access token expires.
    pub expires_at: OffsetDateTime,
}

/// A linked account with its decrypted tokens, for the send path. Debug
/// is not derived: the token strings must never reach a log line.
#[derive(Clone)]
pub struct TwitchCredential {
    /// The public account fields.
    pub account: TwitchAccount,
    /// The access token, decrypted.
    pub access_token: String,
    /// The refresh token, decrypted; `None` when none was stored or its
    /// envelope is corrupt.
    pub refresh_token: Option<String>,
}

/// The inputs of [`Db::upsert_twitch_account`]: the account fields plus
/// the plaintext tokens, which this module encrypts and never stores.
pub struct TwitchAccountInput<'a> {
    /// The Twitch user id.
    pub twitch_user_id: &'a str,
    /// The Twitch login.
    pub login: &'a str,
    /// The Twitch display name.
    pub display_name: &'a str,
    /// The granted scopes, space-joined.
    pub scopes: &'a str,
    /// The access token (plaintext; encrypted before storage).
    pub access_token: &'a str,
    /// The refresh token (plaintext; encrypted before storage).
    pub refresh_token: Option<&'a str>,
    /// When the access token expires.
    pub expires_at: OffsetDateTime,
}

impl Db {
    /// Stores (or replaces) the user's linked Twitch account, encrypting
    /// both tokens with `key` on the way in.
    pub async fn upsert_twitch_account(
        &self,
        key: &TokenKey,
        user_id: Uuid,
        input: &TwitchAccountInput<'_>,
    ) -> Result<TwitchAccount, DbError> {
        let access_blob = token_crypto::encrypt(key, input.access_token.as_bytes())
            .map_err(|_| DbError::SecretSeal)?;
        let refresh_blob = input
            .refresh_token
            .map(|token| token_crypto::encrypt(key, token.as_bytes()))
            .transpose()
            .map_err(|_| DbError::SecretSeal)?;
        let row = sqlx::query_as::<_, TwitchAccount>(
            "INSERT INTO twitch_accounts \
                (user_id, twitch_user_id, login, display_name, scopes, \
                 access_token_blob, refresh_token_blob, expires_at, updated_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, now()) \
             ON CONFLICT (user_id) DO UPDATE SET \
                twitch_user_id = EXCLUDED.twitch_user_id, \
                login = EXCLUDED.login, \
                display_name = EXCLUDED.display_name, \
                scopes = EXCLUDED.scopes, \
                access_token_blob = EXCLUDED.access_token_blob, \
                refresh_token_blob = EXCLUDED.refresh_token_blob, \
                expires_at = EXCLUDED.expires_at, \
                updated_at = now() \
             RETURNING user_id, twitch_user_id, login, display_name, scopes, expires_at",
        )
        .bind(user_id)
        .bind(input.twitch_user_id)
        .bind(input.login)
        .bind(input.display_name)
        .bind(input.scopes)
        .bind(&access_blob)
        .bind(&refresh_blob)
        .bind(input.expires_at)
        .fetch_one(&self.pool)
        .await?;
        Ok(row)
    }

    /// The user's linked account without tokens (for the account view).
    pub async fn twitch_account(&self, user_id: Uuid) -> Result<Option<TwitchAccount>, DbError> {
        let row = sqlx::query_as::<_, TwitchAccount>(
            "SELECT user_id, twitch_user_id, login, display_name, scopes, expires_at \
             FROM twitch_accounts WHERE user_id = $1",
        )
        .bind(user_id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row)
    }

    /// The user's linked account with decrypted tokens, for sending and
    /// refreshing.
    ///
    /// # Errors
    /// [`DbError::SecretSeal`] when the access-token envelope cannot be
    /// decrypted (wrong key or tampered row): the caller treats that like a
    /// missing link and asks the user to relink.
    pub async fn twitch_credential(
        &self,
        key: &TokenKey,
        user_id: Uuid,
    ) -> Result<Option<TwitchCredential>, DbError> {
        #[derive(FromRow)]
        struct Row {
            user_id: Uuid,
            twitch_user_id: String,
            login: String,
            display_name: String,
            scopes: String,
            expires_at: OffsetDateTime,
            access_token_blob: Vec<u8>,
            refresh_token_blob: Option<Vec<u8>>,
        }
        let Some(row) = sqlx::query_as::<_, Row>(
            "SELECT user_id, twitch_user_id, login, display_name, scopes, expires_at, \
                    access_token_blob, refresh_token_blob \
             FROM twitch_accounts WHERE user_id = $1",
        )
        .bind(user_id)
        .fetch_optional(&self.pool)
        .await?
        else {
            return Ok(None);
        };
        let account = TwitchAccount {
            user_id: row.user_id,
            twitch_user_id: row.twitch_user_id,
            login: row.login,
            display_name: row.display_name,
            scopes: row.scopes,
            expires_at: row.expires_at,
        };
        let Ok(access_bytes) = token_crypto::decrypt(key, &row.access_token_blob) else {
            return Err(DbError::SecretSeal);
        };
        let Ok(access_token) = String::from_utf8(access_bytes) else {
            return Err(DbError::SecretSeal);
        };
        let refresh_token = match row
            .refresh_token_blob
            .as_deref()
            .map(|blob| token_crypto::decrypt(key, blob))
        {
            Some(Ok(bytes)) => String::from_utf8(bytes).ok(),
            Some(Err(_)) => None,
            None => None,
        };
        Ok(Some(TwitchCredential {
            account,
            access_token,
            refresh_token,
        }))
    }

    /// Writes back rotated tokens after a refresh (the same user, tokens
    /// only; the profile fields stay as they are).
    pub async fn update_twitch_tokens(
        &self,
        key: &TokenKey,
        user_id: Uuid,
        access_token: &str,
        refresh_token: Option<&str>,
        expires_at: OffsetDateTime,
    ) -> Result<(), DbError> {
        let access_blob =
            token_crypto::encrypt(key, access_token.as_bytes()).map_err(|_| DbError::SecretSeal)?;
        let refresh_blob = refresh_token
            .map(|token| token_crypto::encrypt(key, token.as_bytes()))
            .transpose()
            .map_err(|_| DbError::SecretSeal)?;
        sqlx::query(
            "UPDATE twitch_accounts SET access_token_blob = $2, refresh_token_blob = $3, \
                    expires_at = $4, updated_at = now() \
             WHERE user_id = $1",
        )
        .bind(user_id)
        .bind(&access_blob)
        .bind(&refresh_blob)
        .bind(expires_at)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Unlinks the account: deletes the row (idempotent).
    pub async fn delete_twitch_account(&self, user_id: Uuid) -> Result<(), DbError> {
        sqlx::query("DELETE FROM twitch_accounts WHERE user_id = $1")
            .bind(user_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "twitch_accounts_tests.rs"]
mod tests;
