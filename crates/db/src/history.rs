use std::collections::HashSet;

use time::OffsetDateTime;
use uuid::Uuid;

use crate::Db;
use crate::DbError;
use crate::PlaylistVideoInput;

/// One watch-history entry for a user.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct HistoryRow {
    pub service: String,
    pub video_id: String,
    pub title: Option<String>,
    pub uploader_name: Option<String>,
    pub uploader_url: Option<String>,
    pub thumbnail_url: Option<String>,
    pub duration: Option<i64>,
    pub position_seconds: i64,
    pub watched_at: OffsetDateTime,
}

/// Clamp a reported playback position to `0..=duration` when the duration is
/// known; negative positions become 0.
pub fn clamp_position(position_seconds: i64, duration: Option<i64>) -> i64 {
    let position = position_seconds.max(0);
    match duration {
        Some(duration) => position.min(duration.max(0)),
        None => position,
    }
}

impl Db {
    /// Record (or update) a watch of a video for the user: one row per video,
    /// latest watch wins; the metadata snapshot is filled in only where `None`.
    #[expect(
        clippy::too_many_arguments,
        reason = "each parameter is a distinct snapshot column of the watch"
    )]
    pub async fn record_watch(
        &self,
        user_id: Uuid,
        video_id: &str,
        position_seconds: i64,
        duration: Option<i64>,
        title: Option<&str>,
        uploader_name: Option<&str>,
        uploader_url: Option<&str>,
        thumbnail_url: Option<&str>,
    ) -> Result<(), DbError> {
        let position = clamp_position(position_seconds, duration);
        sqlx::query(
            "INSERT INTO watch_history \
                 (user_id, service, video_id, title, uploader_name, uploader_url, \
                  thumbnail_url, duration, position_seconds, watched_at) \
             VALUES ($1, 'youtube', $2, $3, $4, $5, $6, $7, $8, now()) \
             ON CONFLICT (user_id, service, video_id) DO UPDATE SET \
                 position_seconds = EXCLUDED.position_seconds, \
                 duration = COALESCE(EXCLUDED.duration, watch_history.duration), \
                 title = COALESCE(EXCLUDED.title, watch_history.title), \
                 uploader_name = COALESCE(EXCLUDED.uploader_name, watch_history.uploader_name), \
                 uploader_url = COALESCE(EXCLUDED.uploader_url, watch_history.uploader_url), \
                 thumbnail_url = COALESCE(EXCLUDED.thumbnail_url, watch_history.thumbnail_url), \
                 watched_at = now()",
        )
        .bind(user_id)
        .bind(video_id)
        .bind(title)
        .bind(uploader_name)
        .bind(uploader_url)
        .bind(thumbnail_url)
        .bind(duration)
        .bind(position)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Record a watch that happened at `watched_at`, reported later (an app
    /// that was offline), on the given service. A stored watch that is as new or newer is kept.
    /// Answers whether the stored row still lacks its title.
    pub async fn record_past_watch(
        &self,
        user_id: Uuid,
        service: &str,
        video_id: &str,
        position_seconds: i64,
        duration: Option<i64>,
        watched_at: OffsetDateTime,
    ) -> Result<bool, DbError> {
        let untitled: Option<bool> = sqlx::query_scalar(
            "INSERT INTO watch_history \
                 (user_id, service, video_id, duration, position_seconds, watched_at) \
             VALUES ($1, $2, $3, $4, $5, $6) \
             ON CONFLICT (user_id, service, video_id) DO UPDATE SET \
                 position_seconds = EXCLUDED.position_seconds, \
                 duration = COALESCE(EXCLUDED.duration, watch_history.duration), \
                 watched_at = EXCLUDED.watched_at \
             WHERE watch_history.watched_at < EXCLUDED.watched_at \
             RETURNING title IS NULL",
        )
        .bind(user_id)
        .bind(service)
        .bind(video_id)
        .bind(duration)
        .bind(clamp_position(position_seconds, duration))
        .bind(watched_at)
        .fetch_optional(&self.pool)
        .await?;
        Ok(untitled.unwrap_or(false))
    }

    /// Fill in the details a stored watch lacks; its position and time stay.
    pub async fn describe_watch(
        &self,
        user_id: Uuid,
        details: &PlaylistVideoInput,
    ) -> Result<(), DbError> {
        sqlx::query(
            "UPDATE watch_history SET \
                 title = COALESCE(title, $3), \
                 uploader_name = COALESCE(uploader_name, $4), \
                 uploader_url = COALESCE(uploader_url, $5), \
                 thumbnail_url = COALESCE(thumbnail_url, $6), \
                 duration = COALESCE(duration, $7) \
             WHERE user_id = $1 AND service = 'youtube' AND video_id = $2",
        )
        .bind(user_id)
        .bind(&details.video_id)
        .bind(&details.title)
        .bind(&details.uploader_name)
        .bind(&details.uploader_url)
        .bind(&details.thumbnail_url)
        .bind(details.duration)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Where the user stopped watching, in seconds, if they watched it.
    pub async fn watch_position(
        &self,
        user_id: Uuid,
        service: &str,
        video_id: &str,
    ) -> Result<Option<i64>, DbError> {
        Ok(sqlx::query_scalar(
            "SELECT position_seconds FROM watch_history \
             WHERE user_id = $1 AND service = $2 AND video_id = $3",
        )
        .bind(user_id)
        .bind(service)
        .bind(video_id)
        .fetch_optional(&self.pool)
        .await?)
    }

    /// The user's most recent YouTube watches, newest first (then by video
    /// id inside one millisecond), up to `limit` rows. `before` is the
    /// cursor of the previous page: its last row's watch time (compared
    /// to the millisecond, as the API hands it out) and, when given, its
    /// video id, so rows of that same millisecond after it are not skipped.
    pub async fn list_history(
        &self,
        user_id: Uuid,
        limit: i64,
        before: Option<(OffsetDateTime, Option<&str>)>,
    ) -> Result<Vec<HistoryRow>, DbError> {
        let rows =
            match before {
                Some((before, after_id)) => sqlx::query_as::<_, HistoryRow>(
                    "SELECT service, video_id, title, uploader_name, uploader_url, thumbnail_url, \
                            duration, position_seconds, watched_at \
                     FROM watch_history \
                     WHERE user_id = $1 AND service = 'youtube' \
                       AND (date_trunc('milliseconds', watched_at) \
                                < date_trunc('milliseconds', $2::timestamptz) \
                            OR (date_trunc('milliseconds', watched_at) \
                                    = date_trunc('milliseconds', $2::timestamptz) \
                                AND $3::text IS NOT NULL AND video_id > $3)) \
                     ORDER BY date_trunc('milliseconds', watched_at) DESC, video_id LIMIT $4",
                )
                .bind(user_id)
                .bind(before)
                .bind(after_id)
                .bind(limit)
                .fetch_all(&self.pool)
                .await?,
                None => sqlx::query_as::<_, HistoryRow>(
                    "SELECT service, video_id, title, uploader_name, uploader_url, thumbnail_url, \
                            duration, position_seconds, watched_at \
                     FROM watch_history WHERE user_id = $1 AND service = 'youtube' \
                     ORDER BY date_trunc('milliseconds', watched_at) DESC, video_id LIMIT $2",
                )
                .bind(user_id)
                .bind(limit)
                .fetch_all(&self.pool)
                .await?,
            };
        Ok(rows)
    }

    /// The stored watch row for one of the user's videos, if any.
    pub async fn get_watch(
        &self,
        user_id: Uuid,
        video_id: &str,
    ) -> Result<Option<HistoryRow>, DbError> {
        let row = sqlx::query_as::<_, HistoryRow>(
            "SELECT service, video_id, title, uploader_name, uploader_url, thumbnail_url, \
                    duration, position_seconds, watched_at \
             FROM watch_history WHERE user_id = $1 AND service = 'youtube' AND video_id = $2",
        )
        .bind(user_id)
        .bind(video_id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row)
    }

    /// Remove one of the user's watches; reports whether a row was removed.
    pub async fn delete_watch(&self, user_id: Uuid, video_id: &str) -> Result<bool, DbError> {
        let result = sqlx::query(
            "DELETE FROM watch_history WHERE user_id = $1 AND service = 'youtube' AND video_id = $2",
        )
        .bind(user_id)
        .bind(video_id)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() > 0)
    }

    /// Remove all of the user's watches.
    pub async fn clear_history(&self, user_id: Uuid) -> Result<(), DbError> {
        sqlx::query("DELETE FROM watch_history WHERE user_id = $1")
            .bind(user_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Which of `video_ids` the user has watched: the set behind the web
    /// feed's "hide watched" filter (only the feed's own ids are looked up,
    /// never the whole history).
    pub async fn watched_video_ids(
        &self,
        user_id: Uuid,
        video_ids: &[String],
    ) -> Result<HashSet<String>, DbError> {
        if video_ids.is_empty() {
            return Ok(HashSet::new());
        }
        let rows = sqlx::query_scalar::<_, String>(
            "SELECT video_id FROM watch_history \
             WHERE user_id = $1 AND service = 'youtube' AND video_id = ANY($2)",
        )
        .bind(user_id)
        .bind(video_ids)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().collect())
    }
}

#[cfg(test)]
#[path = "history_tests.rs"]
mod tests;
