//! The per-user YouTube login cookie (yt-auth-2): one row per user, the
//! cookie jar stored as an encrypted envelope ([`crate::token_crypto`])
//! bound to the owning user id, so the database never holds a plaintext
//! cookie and a blob moved to another row does not open. Storing a new
//! cookie replaces the old one and clears its test result; removing it
//! deletes the row.

use std::fmt;
use std::str::FromStr;

use sqlx::FromRow;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Db;
use crate::DbError;
use crate::TokenKey;
use crate::token_crypto;

/// The outcome of the latest "Test my cookies" check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum YouTubeCookieTest {
    /// YouTube accepted the cookie as signed in and served the test video.
    Working,
    /// YouTube answered with a bot check despite the cookie.
    BotCheck,
    /// The cookie no longer signs in (logged out, rotated, expired).
    Expired,
    /// The cookie is malformed or lacks the sign-in cookies.
    Invalid,
}

impl YouTubeCookieTest {
    /// The stored text (the `last_test_result` CHECK values).
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Working => "working",
            Self::BotCheck => "bot_check",
            Self::Expired => "expired",
            Self::Invalid => "invalid",
        }
    }
}

impl FromStr for YouTubeCookieTest {
    type Err = DbError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "working" => Ok(Self::Working),
            "bot_check" => Ok(Self::BotCheck),
            "expired" => Ok(Self::Expired),
            "invalid" => Ok(Self::Invalid),
            // The column's CHECK constraint rules this out.
            _ => Err(DbError::InvalidInput("unknown youtube cookie test result")),
        }
    }
}

/// Everything about a stored cookie that is safe to show its owner. The
/// envelope is deliberately not a field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct YouTubeAccount {
    /// The owning Renard user.
    pub user_id: Uuid,
    /// When the cookie was last stored.
    pub updated_at: OffsetDateTime,
    /// When it was last tested, if since it was stored.
    pub last_test_at: Option<OffsetDateTime>,
    /// The latest test outcome, if any.
    pub last_test_result: Option<YouTubeCookieTest>,
}

/// A decrypted cookie jar. No `Debug` of the value and no `Display`: it
/// leaves this type only through [`YouTubeCookie::expose`].
pub struct YouTubeCookie(String);

impl YouTubeCookie {
    /// The raw cookie jar. Never log or echo it.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for YouTubeCookie {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("YouTubeCookie")
            .field("len", &self.0.len())
            .finish()
    }
}

/// The envelope context: binds a blob to its owner's row.
fn context(user_id: Uuid) -> Vec<u8> {
    let mut context = b"youtube-cookie:".to_vec();
    context.extend_from_slice(user_id.as_bytes());
    context
}

#[derive(FromRow)]
struct AccountRow {
    user_id: Uuid,
    updated_at: OffsetDateTime,
    last_test_at: Option<OffsetDateTime>,
    last_test_result: Option<String>,
}

impl AccountRow {
    fn into_account(self) -> Result<YouTubeAccount, DbError> {
        Ok(YouTubeAccount {
            user_id: self.user_id,
            updated_at: self.updated_at,
            last_test_at: self.last_test_at,
            last_test_result: self
                .last_test_result
                .as_deref()
                .map(str::parse)
                .transpose()?,
        })
    }
}

impl Db {
    /// Stores (or replaces) the user's YouTube cookie, sealing it with
    /// `key` bound to `user_id`. A replaced cookie's test result is
    /// cleared: it described the old cookie.
    pub async fn upsert_youtube_cookie(
        &self,
        key: &TokenKey,
        user_id: Uuid,
        cookie: &str,
    ) -> Result<YouTubeAccount, DbError> {
        let blob = token_crypto::encrypt_bound(key, cookie.as_bytes(), &context(user_id))
            .map_err(|_| DbError::SecretSeal)?;
        let row = sqlx::query_as::<_, AccountRow>(
            "INSERT INTO youtube_accounts (user_id, cookie_blob, updated_at) \
             VALUES ($1, $2, now()) \
             ON CONFLICT (user_id) DO UPDATE SET \
                cookie_blob = EXCLUDED.cookie_blob, \
                updated_at = now(), \
                last_test_at = NULL, \
                last_test_result = NULL \
             RETURNING user_id, updated_at, last_test_at, last_test_result",
        )
        .bind(user_id)
        .bind(&blob)
        .fetch_one(&self.pool)
        .await?;
        row.into_account()
    }

    /// The user's stored-cookie status, without the cookie.
    pub async fn youtube_account(&self, user_id: Uuid) -> Result<Option<YouTubeAccount>, DbError> {
        sqlx::query_as::<_, AccountRow>(
            "SELECT user_id, updated_at, last_test_at, last_test_result \
             FROM youtube_accounts WHERE user_id = $1",
        )
        .bind(user_id)
        .fetch_optional(&self.pool)
        .await?
        .map(AccountRow::into_account)
        .transpose()
    }

    /// The user's decrypted cookie, for a signed-in fetch.
    ///
    /// # Errors
    /// [`DbError::SecretSeal`] when the envelope does not open (another
    /// instance key, a tampered row, or a blob from another user's row):
    /// the caller treats that like a missing cookie and asks for a new one.
    pub async fn youtube_cookie(
        &self,
        key: &TokenKey,
        user_id: Uuid,
    ) -> Result<Option<YouTubeCookie>, DbError> {
        let Some(blob) = sqlx::query_scalar::<_, Vec<u8>>(
            "SELECT cookie_blob FROM youtube_accounts WHERE user_id = $1",
        )
        .bind(user_id)
        .fetch_optional(&self.pool)
        .await?
        else {
            return Ok(None);
        };
        let bytes = token_crypto::decrypt_bound(key, &blob, &context(user_id))
            .map_err(|_| DbError::SecretSeal)?;
        let cookie = String::from_utf8(bytes).map_err(|_| DbError::SecretSeal)?;
        Ok(Some(YouTubeCookie(cookie)))
    }

    /// Records a "Test my cookies" outcome. Returns `false` when the user
    /// has no stored cookie (nothing recorded).
    pub async fn record_youtube_cookie_test(
        &self,
        user_id: Uuid,
        result: YouTubeCookieTest,
    ) -> Result<bool, DbError> {
        let done = sqlx::query(
            "UPDATE youtube_accounts SET last_test_at = now(), last_test_result = $2 \
             WHERE user_id = $1",
        )
        .bind(user_id)
        .bind(result.as_str())
        .execute(&self.pool)
        .await?;
        Ok(done.rows_affected() > 0)
    }

    /// Replaces the stored cookie with the session keeper's renewed copy
    /// of it (sabr-web-1), keeping the save time and test result: the
    /// session is the same one the user saved. Returns `false` when the
    /// user has no stored cookie (it was removed meanwhile; nothing is
    /// written).
    pub async fn refresh_youtube_cookie(
        &self,
        key: &TokenKey,
        user_id: Uuid,
        cookie: &str,
    ) -> Result<bool, DbError> {
        let blob = token_crypto::encrypt_bound(key, cookie.as_bytes(), &context(user_id))
            .map_err(|_| DbError::SecretSeal)?;
        let done = sqlx::query("UPDATE youtube_accounts SET cookie_blob = $2 WHERE user_id = $1")
            .bind(user_id)
            .bind(&blob)
            .execute(&self.pool)
            .await?;
        Ok(done.rows_affected() > 0)
    }

    /// Every user with a stored cookie, oldest save first (the session
    /// keeper takes them over at startup).
    pub async fn youtube_cookie_users(&self) -> Result<Vec<Uuid>, DbError> {
        Ok(sqlx::query_scalar::<_, Uuid>(
            "SELECT user_id FROM youtube_accounts ORDER BY updated_at, user_id",
        )
        .fetch_all(&self.pool)
        .await?)
    }

    /// Removes the stored cookie (idempotent).
    pub async fn delete_youtube_account(&self, user_id: Uuid) -> Result<(), DbError> {
        sqlx::query("DELETE FROM youtube_accounts WHERE user_id = $1")
            .bind(user_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "youtube_accounts_tests.rs"]
mod tests;
