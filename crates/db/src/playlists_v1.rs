//! The LibreTube v1 playlist queries: the user's playlists and their videos
//! with the uploader fields the v1 sync API carries.

use uuid::Uuid;

use crate::Db;
use crate::DbError;

/// The user's playlist as shown by the v1 sync API.
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct V1Playlist {
    /// The playlist's id.
    pub id: Uuid,
    /// The playlist's name.
    pub name: String,
    /// The playlist's description.
    pub description: String,
    /// The playlist's thumbnail, or the first video's thumbnail, if stored.
    pub thumbnail_url: Option<String>,
    /// The number of videos in the playlist.
    pub video_count: i64,
}

/// A playlist video as used by the v1 sync API, for input and output.
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct V1Video {
    /// The video's id.
    pub video_id: String,
    /// The video's title, if known.
    pub title: Option<String>,
    /// The video's thumbnail, if known.
    pub thumbnail_url: Option<String>,
    /// The video's duration in milliseconds, if known.
    pub duration: Option<i64>,
    /// The video's upload date as epoch milliseconds, if known.
    pub upload_date: Option<i64>,
    /// The uploader's channel id, if known.
    pub uploader_channel_id: Option<String>,
    /// The uploader's name, if known.
    pub uploader_name: Option<String>,
    /// The uploader's avatar, if known.
    pub uploader_avatar: Option<String>,
    /// Whether the uploader is verified.
    pub uploader_verified: bool,
}

impl Db {
    /// The user's playlists, oldest first; the thumbnail falls back to the
    /// first video's thumbnail.
    pub async fn list_playlists_v1(&self, user_id: Uuid) -> Result<Vec<V1Playlist>, DbError> {
        let rows = sqlx::query_as::<_, V1Playlist>(
            "SELECT p.id, p.name, p.description, \
                     COALESCE(p.thumbnail_url, (SELECT pv.thumbnail_url \
                        FROM playlist_videos pv WHERE pv.playlist_id = p.id \
                        ORDER BY pv.position LIMIT 1)) AS thumbnail_url, \
                     (SELECT COUNT(*) FROM playlist_videos pv \
                        WHERE pv.playlist_id = p.id) AS video_count \
             FROM playlists p WHERE p.user_id = $1 ORDER BY p.created_at",
        )
        .bind(user_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }

    /// The playlist owned by the user with the given id and its video count;
    /// `None` when the playlist does not exist or belongs to someone else.
    pub async fn get_playlist_v1(
        &self,
        user_id: Uuid,
        playlist_id: Uuid,
    ) -> Result<Option<V1Playlist>, DbError> {
        let row = sqlx::query_as::<_, V1Playlist>(
            "SELECT p.id, p.name, p.description, \
                     COALESCE(p.thumbnail_url, (SELECT pv.thumbnail_url \
                        FROM playlist_videos pv WHERE pv.playlist_id = p.id \
                        ORDER BY pv.position LIMIT 1)) AS thumbnail_url, \
                     (SELECT COUNT(*) FROM playlist_videos pv \
                        WHERE pv.playlist_id = p.id) AS video_count \
             FROM playlists p WHERE p.id = $2 AND p.user_id = $1",
        )
        .bind(user_id)
        .bind(playlist_id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row)
    }

    /// Create a new empty playlist owned by the user; returns its id.
    /// [`DbError::LimitReached`] when the user already has
    /// [`crate::MAX_USER_PLAYLISTS`], as for [`Db::create_playlist`].
    pub async fn create_playlist_v1(
        &self,
        user_id: Uuid,
        name: &str,
        description: &str,
        thumbnail_url: Option<&str>,
    ) -> Result<Uuid, DbError> {
        let row: Option<(Uuid,)> = sqlx::query_as(
            "INSERT INTO playlists (user_id, service, name, description, thumbnail_url) \
             SELECT $1, 'youtube', $2, $3, $4 \
             WHERE (SELECT count(*) FROM playlists WHERE user_id = $1) < $5 \
             RETURNING id",
        )
        .bind(user_id)
        .bind(name)
        .bind(description)
        .bind(thumbnail_url)
        .bind(crate::MAX_USER_PLAYLISTS)
        .fetch_optional(&self.pool)
        .await?;
        row.map(|row| row.0).ok_or(crate::playlists::PLAYLIST_LIMIT)
    }

    /// Update the playlist owned by the user, including the thumbnail
    /// (`None` clears it); bumps `updated_at`; `false` when the playlist
    /// does not exist or belongs to someone else.
    pub async fn update_playlist_v1(
        &self,
        user_id: Uuid,
        playlist_id: Uuid,
        name: &str,
        description: &str,
        thumbnail_url: Option<&str>,
    ) -> Result<bool, DbError> {
        let updated = sqlx::query(
            "UPDATE playlists SET name = $3, description = $4, thumbnail_url = $5, \
             updated_at = now() WHERE id = $2 AND user_id = $1",
        )
        .bind(user_id)
        .bind(playlist_id)
        .bind(name)
        .bind(description)
        .bind(thumbnail_url)
        .execute(&self.pool)
        .await?
        .rows_affected();
        Ok(updated > 0)
    }

    /// The playlist's videos in position order, with the v1 uploader fields;
    /// the caller has already checked ownership.
    pub async fn list_playlist_videos_v1(
        &self,
        playlist_id: Uuid,
    ) -> Result<Vec<V1Video>, DbError> {
        let rows = sqlx::query_as::<_, V1Video>(
            "SELECT video_id, title, thumbnail_url, duration, upload_date, \
                     uploader_channel_id, uploader_name, uploader_avatar, uploader_verified \
             FROM playlist_videos WHERE playlist_id = $1 ORDER BY position",
        )
        .bind(playlist_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }

    /// Append the videos after the playlist's current last position, in input
    /// order, in one transaction; duplicates of a video id are allowed.
    pub async fn append_playlist_videos_v1(
        &self,
        playlist_id: Uuid,
        videos: &[V1Video],
    ) -> Result<(), DbError> {
        if videos.is_empty() {
            return Ok(());
        }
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
        let mut ids = Vec::with_capacity(videos.len());
        let mut titles = Vec::with_capacity(videos.len());
        let mut thumbnails = Vec::with_capacity(videos.len());
        let mut durations = Vec::with_capacity(videos.len());
        let mut upload_dates = Vec::with_capacity(videos.len());
        let mut channel_ids = Vec::with_capacity(videos.len());
        let mut uploader_names = Vec::with_capacity(videos.len());
        let mut avatars = Vec::with_capacity(videos.len());
        let mut verified = Vec::with_capacity(videos.len());
        for video in videos {
            ids.push(video.video_id.as_str());
            titles.push(video.title.as_deref());
            thumbnails.push(video.thumbnail_url.as_deref());
            durations.push(video.duration);
            upload_dates.push(video.upload_date);
            channel_ids.push(video.uploader_channel_id.as_deref());
            uploader_names.push(video.uploader_name.as_deref());
            avatars.push(video.uploader_avatar.as_deref());
            verified.push(video.uploader_verified);
        }
        sqlx::query(
            "INSERT INTO playlist_videos \
             (playlist_id, position, video_id, title, thumbnail_url, duration, \
              upload_date, uploader_channel_id, uploader_name, uploader_avatar, \
              uploader_verified) \
             SELECT $1, $2 + v.n, v.video_id, v.title, v.thumbnail_url, v.duration, \
                    v.upload_date, v.uploader_channel_id, v.uploader_name, v.uploader_avatar, \
                    v.uploader_verified \
             FROM unnest($3::text[], $4::text[], $5::text[], $6::bigint[], $7::bigint[], \
                         $8::text[], $9::text[], $10::text[], $11::boolean[]) \
                  WITH ORDINALITY AS v(video_id, title, thumbnail_url, duration, upload_date, \
                                       uploader_channel_id, uploader_name, uploader_avatar, \
                                       uploader_verified, n)",
        )
        .bind(playlist_id)
        .bind(next.0.unwrap_or(-1))
        .bind(ids)
        .bind(titles)
        .bind(thumbnails)
        .bind(durations)
        .bind(upload_dates)
        .bind(channel_ids)
        .bind(uploader_names)
        .bind(avatars)
        .bind(verified)
        .execute(&mut *transaction)
        .await?;
        transaction.commit().await?;
        Ok(())
    }

    /// Remove the first occurrence of the video id, by position, renumbering
    /// the rest dense; `false` when the playlist has no such video.
    pub async fn remove_playlist_video_by_id_v1(
        &self,
        playlist_id: Uuid,
        video_id: &str,
    ) -> Result<bool, DbError> {
        // MIN always returns one row, NULL when there is no match.
        let row: (Option<i64>,) = sqlx::query_as(
            "SELECT MIN(position) FROM playlist_videos \
             WHERE playlist_id = $1 AND video_id = $2",
        )
        .bind(playlist_id)
        .bind(video_id)
        .fetch_one(&self.pool)
        .await?;
        match row.0 {
            Some(position) => self.remove_playlist_video_at(playlist_id, position).await,
            None => Ok(false),
        }
    }
}

#[cfg(test)]
#[path = "playlists_v1_tests.rs"]
mod tests;
