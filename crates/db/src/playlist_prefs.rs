//! The playlist-pref queries: per-playlist settings for the user's client.

use uuid::Uuid;

use crate::Db;
use crate::DbError;

/// The user's preference for a playlist.
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct PlaylistPref {
    /// The playlist's id (own uuid string or external id).
    pub playlist_id: String,
    /// Whether to remember watch positions for the playlist.
    pub remember_positions: bool,
}

impl Db {
    /// The user's playlist prefs, in playlist-id order.
    pub async fn list_playlist_prefs(&self, user_id: Uuid) -> Result<Vec<PlaylistPref>, DbError> {
        let rows = sqlx::query_as::<_, PlaylistPref>(
            "SELECT playlist_id, remember_positions FROM playlist_prefs \
             WHERE user_id = $1 AND service = 'youtube' ORDER BY playlist_id ASC",
        )
        .bind(user_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }

    /// The user's remember-positions flag for the given playlist; `None`
    /// when no pref was stored.
    pub async fn get_playlist_pref(
        &self,
        user_id: Uuid,
        playlist_id: &str,
    ) -> Result<Option<bool>, DbError> {
        let row: Option<(bool,)> = sqlx::query_as(
            "SELECT remember_positions FROM playlist_prefs \
             WHERE user_id = $1 AND service = 'youtube' AND playlist_id = $2",
        )
        .bind(user_id)
        .bind(playlist_id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(|(remember_positions,)| remember_positions))
    }

    /// Store or update the user's remember-positions flag for a playlist.
    pub async fn set_playlist_pref(
        &self,
        user_id: Uuid,
        playlist_id: &str,
        remember_positions: bool,
    ) -> Result<(), DbError> {
        sqlx::query(
            "INSERT INTO playlist_prefs \
             (user_id, service, playlist_id, remember_positions) \
             VALUES ($1, 'youtube', $2, $3) \
             ON CONFLICT (user_id, service, playlist_id) DO UPDATE SET \
              remember_positions = EXCLUDED.remember_positions, \
              updated_at = now()",
        )
        .bind(user_id)
        .bind(playlist_id)
        .bind(remember_positions)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Delete the user's pref for the given playlist; `true` when a row
    /// was deleted.
    pub async fn delete_playlist_pref(
        &self,
        user_id: Uuid,
        playlist_id: &str,
    ) -> Result<bool, DbError> {
        let deleted = sqlx::query(
            "DELETE FROM playlist_prefs \
             WHERE user_id = $1 AND service = 'youtube' AND playlist_id = $2",
        )
        .bind(user_id)
        .bind(playlist_id)
        .execute(&self.pool)
        .await?
        .rows_affected();
        Ok(deleted > 0)
    }
}

#[cfg(test)]
#[path = "playlist_prefs_tests.rs"]
mod tests;
