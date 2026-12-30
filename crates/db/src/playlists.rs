use uuid::Uuid;

use crate::Db;
use crate::DbError;

/// One playlist with its current video count and the first video's thumbnail.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Playlist {
    pub id: Uuid,
    pub name: String,
    pub description: String,
    pub thumbnail: Option<String>,
    pub video_count: i64,
}

/// A playlist owned by someone, for the public read endpoint.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct PublicPlaylist {
    pub id: Uuid,
    pub name: String,
    pub description: String,
    pub uploader: String,
    pub video_count: i64,
}

/// A stored video snapshot row inside a playlist.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct PlaylistVideo {
    pub position: i64,
    pub video_id: String,
    pub title: Option<String>,
    pub uploader_name: Option<String>,
    pub uploader_url: Option<String>,
    pub thumbnail_url: Option<String>,
    pub duration: Option<i64>,
}

/// A video to add to a playlist, with its best-effort metadata snapshot.
#[derive(Debug, Clone)]
pub struct PlaylistVideoInput {
    pub video_id: String,
    pub title: Option<String>,
    pub uploader_name: Option<String>,
    pub uploader_url: Option<String>,
    pub thumbnail_url: Option<String>,
    pub duration: Option<i64>,
}

/// The most playlists one user may keep (decisions-d): creating or
/// importing one more fails with [`DbError::LimitReached`].
pub const MAX_USER_PLAYLISTS: i64 = 200;

/// The [`DbError::LimitReached`] of a user at [`MAX_USER_PLAYLISTS`].
pub(crate) const PLAYLIST_LIMIT: DbError = DbError::LimitReached("playlists per user");

impl Db {
    /// Create a new empty playlist for the user; returns its id.
    /// [`DbError::LimitReached`] when the user already has
    /// [`MAX_USER_PLAYLISTS`] (checked in the same statement; creations
    /// racing at the limit may each pass, a household-sized overshoot).
    pub async fn create_playlist(&self, user_id: Uuid, name: &str) -> Result<Uuid, DbError> {
        let row: Option<(Uuid,)> = sqlx::query_as(
            "INSERT INTO playlists (user_id, service, name) \
             SELECT $1, 'youtube', $2 \
             WHERE (SELECT count(*) FROM playlists WHERE user_id = $1) < $3 \
             RETURNING id",
        )
        .bind(user_id)
        .bind(name)
        .bind(MAX_USER_PLAYLISTS)
        .fetch_optional(&self.pool)
        .await?;
        row.map(|row| row.0).ok_or(PLAYLIST_LIMIT)
    }

    /// The user's playlists, oldest first.
    pub async fn list_playlists(&self, user_id: Uuid) -> Result<Vec<Playlist>, DbError> {
        let rows = sqlx::query_as::<_, Playlist>(
            "SELECT p.id, p.name, p.description, \
                     (SELECT pv.thumbnail_url FROM playlist_videos pv \
                        WHERE pv.playlist_id = p.id ORDER BY pv.position LIMIT 1) AS thumbnail, \
                     (SELECT COUNT(*) FROM playlist_videos pv WHERE pv.playlist_id = p.id) AS video_count \
             FROM playlists p WHERE p.user_id = $1 ORDER BY p.created_at",
        )
        .bind(user_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }

    /// Whether the playlist exists and belongs to the user.
    pub async fn playlist_exists_for_user(
        &self,
        user_id: Uuid,
        playlist_id: Uuid,
    ) -> Result<bool, DbError> {
        let row: (bool,) = sqlx::query_as(
            "SELECT EXISTS (SELECT 1 FROM playlists WHERE id = $1 AND user_id = $2)",
        )
        .bind(playlist_id)
        .bind(user_id)
        .fetch_one(&self.pool)
        .await?;
        Ok(row.0)
    }

    /// Number of videos stored in the playlist.
    pub async fn playlist_video_count(&self, playlist_id: Uuid) -> Result<i64, DbError> {
        let row: (i64,) =
            sqlx::query_as("SELECT COUNT(*) FROM playlist_videos WHERE playlist_id = $1")
                .bind(playlist_id)
                .fetch_one(&self.pool)
                .await?;
        Ok(row.0)
    }

    /// Rename the user's playlist.
    pub async fn rename_playlist(
        &self,
        user_id: Uuid,
        playlist_id: Uuid,
        name: &str,
    ) -> Result<(), DbError> {
        sqlx::query(
            "UPDATE playlists SET name = $3, updated_at = now() WHERE id = $1 AND user_id = $2",
        )
        .bind(playlist_id)
        .bind(user_id)
        .bind(name)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Set the description of the user's playlist.
    pub async fn set_playlist_description(
        &self,
        user_id: Uuid,
        playlist_id: Uuid,
        description: &str,
    ) -> Result<(), DbError> {
        sqlx::query(
            "UPDATE playlists SET description = $3, updated_at = now() \
             WHERE id = $1 AND user_id = $2",
        )
        .bind(playlist_id)
        .bind(user_id)
        .bind(description)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Delete the user's playlist, its videos and its pref.
    pub async fn delete_playlist(&self, user_id: Uuid, playlist_id: Uuid) -> Result<(), DbError> {
        let deleted = sqlx::query("DELETE FROM playlists WHERE id = $1 AND user_id = $2")
            .bind(playlist_id)
            .bind(user_id)
            .execute(&self.pool)
            .await?
            .rows_affected();
        if deleted > 0 {
            self.delete_playlist_pref(user_id, &playlist_id.to_string())
                .await?;
        }
        Ok(())
    }

    /// Append a batch of videos to the playlist, one transaction, starting
    /// positions after the current maximum. Returns the number inserted.
    pub async fn add_playlist_videos(
        &self,
        playlist_id: Uuid,
        videos: &[PlaylistVideoInput],
    ) -> Result<u64, DbError> {
        let mut transaction = self.pool.begin().await?;
        // Lock the playlist row so a concurrent append re-reads the position
        // after this transaction commits.
        let _: Option<(Uuid,)> =
            sqlx::query_as("SELECT id FROM playlists WHERE id = $1 FOR UPDATE")
                .bind(playlist_id)
                .fetch_optional(&mut *transaction)
                .await?;
        let next: (Option<i64>,) =
            sqlx::query_as("SELECT MAX(position) FROM playlist_videos WHERE playlist_id = $1")
                .bind(playlist_id)
                .fetch_one(&mut *transaction)
                .await?;
        // One insert for the whole batch, not one per video: row n
        // (1-based) goes to the position n after the current maximum.
        if !videos.is_empty() {
            let mut ids = Vec::with_capacity(videos.len());
            let mut titles = Vec::with_capacity(videos.len());
            let mut uploader_names = Vec::with_capacity(videos.len());
            let mut uploader_urls = Vec::with_capacity(videos.len());
            let mut thumbnails = Vec::with_capacity(videos.len());
            let mut durations = Vec::with_capacity(videos.len());
            for video in videos {
                ids.push(video.video_id.as_str());
                titles.push(video.title.as_deref());
                uploader_names.push(video.uploader_name.as_deref());
                uploader_urls.push(video.uploader_url.as_deref());
                thumbnails.push(video.thumbnail_url.as_deref());
                durations.push(video.duration);
            }
            sqlx::query(
                "INSERT INTO playlist_videos \
                 (playlist_id, position, video_id, title, uploader_name, uploader_url, \
                  thumbnail_url, duration) \
                 SELECT $1, $2 + v.n, v.video_id, v.title, v.uploader_name, v.uploader_url, \
                        v.thumbnail_url, v.duration \
                 FROM unnest($3::text[], $4::text[], $5::text[], $6::text[], $7::text[], \
                             $8::bigint[]) \
                      WITH ORDINALITY AS v(video_id, title, uploader_name, uploader_url, \
                                           thumbnail_url, duration, n)",
            )
            .bind(playlist_id)
            .bind(next.0.unwrap_or(-1))
            .bind(ids)
            .bind(titles)
            .bind(uploader_names)
            .bind(uploader_urls)
            .bind(thumbnails)
            .bind(durations)
            .execute(&mut *transaction)
            .await?;
        }
        transaction.commit().await?;
        Ok(videos.len() as u64)
    }

    /// Remove the video at a 0-based position and renumber the rest dense in
    /// one transaction; `true` when a row was removed.
    pub async fn remove_playlist_video_at(
        &self,
        playlist_id: Uuid,
        position: i64,
    ) -> Result<bool, DbError> {
        let mut transaction = self.pool.begin().await?;
        let deleted =
            sqlx::query("DELETE FROM playlist_videos WHERE playlist_id = $1 AND position = $2")
                .bind(playlist_id)
                .bind(position)
                .execute(&mut *transaction)
                .await?
                .rows_affected();
        if deleted > 0 {
            // Two steps: the primary key (playlist_id, position) is checked
            // row by row, so shifting in place fails whenever a row is moved
            // onto a position whose old row has not moved yet. Positions are
            // never negative, so the first step parks the rows clear of them.
            sqlx::query(
                "UPDATE playlist_videos SET position = -position \
                 WHERE playlist_id = $1 AND position > $2",
            )
            .bind(playlist_id)
            .bind(position)
            .execute(&mut *transaction)
            .await?;
            sqlx::query(
                "UPDATE playlist_videos SET position = -position - 1 \
                 WHERE playlist_id = $1 AND position < 0",
            )
            .bind(playlist_id)
            .execute(&mut *transaction)
            .await?;
        }
        transaction.commit().await?;
        Ok(deleted > 0)
    }

    /// Remove every video from the playlist.
    pub async fn clear_playlist(&self, playlist_id: Uuid) -> Result<(), DbError> {
        sqlx::query("DELETE FROM playlist_videos WHERE playlist_id = $1")
            .bind(playlist_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// A playlist by its id, with the owner's username, or `None` when absent.
    pub async fn get_public_playlist(
        &self,
        playlist_id: Uuid,
    ) -> Result<Option<PublicPlaylist>, DbError> {
        let row = sqlx::query_as::<_, PublicPlaylist>(
            "SELECT p.id, p.name, p.description, u.username AS uploader, \
                     (SELECT COUNT(*) FROM playlist_videos pv WHERE pv.playlist_id = p.id) AS video_count \
             FROM playlists p JOIN users u ON u.id = p.user_id \
             WHERE p.id = $1",
        )
        .bind(playlist_id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row)
    }

    /// The videos of a playlist in stored order.
    pub async fn list_playlist_videos(
        &self,
        playlist_id: Uuid,
    ) -> Result<Vec<PlaylistVideo>, DbError> {
        let rows = sqlx::query_as::<_, PlaylistVideo>(
            "SELECT position, video_id, title, uploader_name, uploader_url, thumbnail_url, duration \
             FROM playlist_videos WHERE playlist_id = $1 ORDER BY position",
        )
        .bind(playlist_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }
}

#[cfg(test)]
#[path = "playlists_tests.rs"]
mod tests;
