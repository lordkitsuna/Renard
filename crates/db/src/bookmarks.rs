//! The playlist-bookmark queries: external playlists the user has saved.

use uuid::Uuid;

use crate::Db;
use crate::DbError;

/// A saved external playlist, as shown by the v1 sync API.
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct Bookmark {
    /// The external playlist's id.
    pub playlist_id: String,
    /// The playlist's title.
    pub title: String,
    /// The playlist's description.
    pub description: String,
    /// The playlist's thumbnail, if known.
    pub thumbnail_url: Option<String>,
    /// The playlist's video count, if known.
    pub video_count: Option<i64>,
    /// The uploader's channel id, if known.
    pub uploader_channel_id: Option<String>,
    /// The uploader's name.
    pub uploader_name: String,
    /// The uploader's avatar, if known.
    pub uploader_avatar: Option<String>,
    /// Whether the uploader is verified.
    pub uploader_verified: bool,
}

impl Db {
    /// The user's bookmarks, newest added first.
    pub async fn list_bookmarks(&self, user_id: Uuid) -> Result<Vec<Bookmark>, DbError> {
        let rows = sqlx::query_as::<_, Bookmark>(
            "SELECT playlist_id, title, description, thumbnail_url, video_count, \
                     uploader_channel_id, uploader_name, uploader_avatar, uploader_verified \
             FROM playlist_bookmarks WHERE user_id = $1 AND service = 'youtube' \
             ORDER BY added_at DESC",
        )
        .bind(user_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }

    /// The user's bookmark with the given playlist id; `None` when it does
    /// not exist.
    pub async fn get_bookmark(
        &self,
        user_id: Uuid,
        playlist_id: &str,
    ) -> Result<Option<Bookmark>, DbError> {
        let row = sqlx::query_as::<_, Bookmark>(
            "SELECT playlist_id, title, description, thumbnail_url, video_count, \
                     uploader_channel_id, uploader_name, uploader_avatar, uploader_verified \
             FROM playlist_bookmarks \
             WHERE user_id = $1 AND service = 'youtube' AND playlist_id = $2",
        )
        .bind(user_id)
        .bind(playlist_id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row)
    }

    /// Insert the user's bookmark, or update every field on conflict.
    pub async fn upsert_bookmark(&self, user_id: Uuid, bookmark: &Bookmark) -> Result<(), DbError> {
        sqlx::query(
            "INSERT INTO playlist_bookmarks \
             (user_id, service, playlist_id, title, description, thumbnail_url, \
              video_count, uploader_channel_id, uploader_name, uploader_avatar, \
              uploader_verified) \
             VALUES ($1, 'youtube', $2, $3, $4, $5, $6, $7, $8, $9, $10) \
             ON CONFLICT (user_id, service, playlist_id) DO UPDATE SET \
              title = EXCLUDED.title, description = EXCLUDED.description, \
              thumbnail_url = EXCLUDED.thumbnail_url, \
              video_count = EXCLUDED.video_count, \
              uploader_channel_id = EXCLUDED.uploader_channel_id, \
              uploader_name = EXCLUDED.uploader_name, \
              uploader_avatar = EXCLUDED.uploader_avatar, \
              uploader_verified = EXCLUDED.uploader_verified",
        )
        .bind(user_id)
        .bind(&bookmark.playlist_id)
        .bind(&bookmark.title)
        .bind(&bookmark.description)
        .bind(&bookmark.thumbnail_url)
        .bind(bookmark.video_count)
        .bind(&bookmark.uploader_channel_id)
        .bind(&bookmark.uploader_name)
        .bind(&bookmark.uploader_avatar)
        .bind(bookmark.uploader_verified)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Delete the user's bookmark with the given playlist id; `true` when a
    /// row was deleted.
    pub async fn delete_bookmark(&self, user_id: Uuid, playlist_id: &str) -> Result<bool, DbError> {
        let deleted = sqlx::query(
            "DELETE FROM playlist_bookmarks \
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
#[path = "bookmarks_tests.rs"]
mod tests;
