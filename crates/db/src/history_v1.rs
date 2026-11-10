use time::OffsetDateTime;
use uuid::Uuid;

use crate::Db;
use crate::DbError;
use crate::clamp_position;

/// One watch-history entry in the LibreTube v1 sync shape: every field is
/// taken from the client and `added_date` is the epoch-millis of `watched_at`.
#[derive(Debug, Clone)]
pub struct WatchV1 {
    pub video_id: String,
    pub title: Option<String>,
    pub thumbnail_url: Option<String>,
    pub duration: Option<i64>,
    pub upload_date: Option<i64>,
    pub uploader_channel_id: Option<String>,
    pub uploader_name: Option<String>,
    pub uploader_avatar: Option<String>,
    pub uploader_verified: bool,
    pub watched_state: String,
    pub position_millis: Option<i64>,
    pub added_date: i64,
}

/// Stored row; `position_millis` falls back to the legacy seconds when the
/// row was written before the v1 columns existed.
#[derive(Debug, sqlx::FromRow)]
struct RowV1 {
    video_id: String,
    title: Option<String>,
    thumbnail_url: Option<String>,
    duration: Option<i64>,
    upload_date: Option<i64>,
    uploader_channel_id: Option<String>,
    uploader_name: Option<String>,
    uploader_avatar: Option<String>,
    uploader_verified: bool,
    watched_state: String,
    position_millis: Option<i64>,
    watched_at: OffsetDateTime,
}

impl RowV1 {
    fn into_watch_v1(self) -> WatchV1 {
        WatchV1 {
            video_id: self.video_id,
            title: self.title,
            thumbnail_url: self.thumbnail_url,
            duration: self.duration,
            upload_date: self.upload_date,
            uploader_channel_id: self.uploader_channel_id,
            uploader_name: self.uploader_name,
            uploader_avatar: self.uploader_avatar,
            uploader_verified: self.uploader_verified,
            watched_state: self.watched_state,
            position_millis: self.position_millis,
            added_date: (self.watched_at.unix_timestamp_nanos() / 1_000_000) as i64,
        }
    }
}

const WATCH_V1_COLUMNS: &str = "video_id, title, thumbnail_url, duration, upload_date, \
     uploader_channel_id, uploader_name, uploader_avatar, uploader_verified, \
     COALESCE(watched_state, 'watching') AS watched_state, \
     COALESCE(position_millis, NULLIF(position_seconds, 0) * 1000) AS position_millis, \
     watched_at";

const WATCH_V1_FROM: &str = "FROM watch_history WHERE service = 'youtube'";

/// The epoch-millis as a timestamp; an error when the value is outside the
/// range the timestamp type stores.
fn at_epoch_millis(added_date: i64) -> Result<OffsetDateTime, DbError> {
    OffsetDateTime::from_unix_timestamp_nanos(added_date as i128 * 1_000_000)
        .map_err(|_| DbError::InvalidInput("added_date"))
}

impl Db {
    /// Record (or replace) a v1 watch: one row per video, latest upsert wins,
    /// every stored column is taken from the input.
    pub async fn upsert_watch_v1(&self, user_id: Uuid, watch: &WatchV1) -> Result<(), DbError> {
        let position_seconds =
            clamp_position(watch.position_millis.unwrap_or(0) / 1000, watch.duration);
        sqlx::query(
            "INSERT INTO watch_history \
                 (user_id, service, video_id, title, thumbnail_url, duration, upload_date, \
                  uploader_channel_id, uploader_name, uploader_avatar, uploader_verified, \
                  watched_state, position_millis, position_seconds, watched_at) \
             VALUES ($1, 'youtube', $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14) \
             ON CONFLICT (user_id, service, video_id) DO UPDATE SET \
                 title = EXCLUDED.title, \
                 thumbnail_url = EXCLUDED.thumbnail_url, \
                 duration = EXCLUDED.duration, \
                 upload_date = EXCLUDED.upload_date, \
                 uploader_channel_id = EXCLUDED.uploader_channel_id, \
                 uploader_name = EXCLUDED.uploader_name, \
                 uploader_avatar = EXCLUDED.uploader_avatar, \
                 uploader_verified = EXCLUDED.uploader_verified, \
                 watched_state = EXCLUDED.watched_state, \
                 position_millis = EXCLUDED.position_millis, \
                 position_seconds = EXCLUDED.position_seconds, \
                 watched_at = EXCLUDED.watched_at",
        )
        .bind(user_id)
        .bind(&watch.video_id)
        .bind(&watch.title)
        .bind(&watch.thumbnail_url)
        .bind(watch.duration)
        .bind(watch.upload_date)
        .bind(&watch.uploader_channel_id)
        .bind(&watch.uploader_name)
        .bind(&watch.uploader_avatar)
        .bind(watch.uploader_verified)
        .bind(&watch.watched_state)
        .bind(watch.position_millis)
        .bind(position_seconds)
        .bind(at_epoch_millis(watch.added_date)?)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Update only the v1 metadata of an existing watch (state, position and
    /// time); reports whether the row existed.
    pub async fn update_watch_meta_v1(
        &self,
        user_id: Uuid,
        video_id: &str,
        watched_state: &str,
        position_millis: Option<i64>,
        added_date: i64,
    ) -> Result<bool, DbError> {
        let stored = sqlx::query_as::<_, (Option<i64>,)>(
            "SELECT duration FROM watch_history \
             WHERE user_id = $1 AND service = 'youtube' AND video_id = $2",
        )
        .bind(user_id)
        .bind(video_id)
        .fetch_optional(&self.pool)
        .await?;
        let Some((duration,)) = stored else {
            return Ok(false);
        };
        let position_seconds = clamp_position(position_millis.unwrap_or(0) / 1000, duration);
        let result = sqlx::query(
            "UPDATE watch_history \
             SET watched_state = $3, position_millis = $4, \
                 position_seconds = $5, watched_at = $6 \
             WHERE user_id = $1 AND service = 'youtube' AND video_id = $2",
        )
        .bind(user_id)
        .bind(video_id)
        .bind(watched_state)
        .bind(position_millis)
        .bind(position_seconds)
        .bind(at_epoch_millis(added_date)?)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() > 0)
    }

    /// The v1 watch row for one of the user's videos, if any.
    pub async fn get_watch_v1(
        &self,
        user_id: Uuid,
        video_id: &str,
    ) -> Result<Option<WatchV1>, DbError> {
        let row = sqlx::query_as::<_, RowV1>(sqlx::AssertSqlSafe(format!(
            "SELECT {WATCH_V1_COLUMNS} {WATCH_V1_FROM} AND user_id = $1 AND video_id = $2"
        )))
        .bind(user_id)
        .bind(video_id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(RowV1::into_watch_v1))
    }

    /// The user's v1 watches, newest first, one page of `limit` rows after
    /// `offset`; when `state` is given only that exact state is listed.
    pub async fn list_watch_v1(
        &self,
        user_id: Uuid,
        offset: i64,
        limit: i64,
        state: Option<&str>,
    ) -> Result<Vec<WatchV1>, DbError> {
        let rows = match state {
            Some(state) => {
                sqlx::query_as::<_, RowV1>(sqlx::AssertSqlSafe(format!(
                    "SELECT {WATCH_V1_COLUMNS} {WATCH_V1_FROM} \
                 AND user_id = $1 AND watched_state = $2 \
                 ORDER BY watched_at DESC, video_id ASC LIMIT $3 OFFSET $4"
                )))
                .bind(user_id)
                .bind(state)
                .bind(limit)
                .bind(offset)
                .fetch_all(&self.pool)
                .await?
            }
            None => {
                sqlx::query_as::<_, RowV1>(sqlx::AssertSqlSafe(format!(
                    "SELECT {WATCH_V1_COLUMNS} {WATCH_V1_FROM} AND user_id = $1 \
                 ORDER BY watched_at DESC, video_id ASC LIMIT $2 OFFSET $3"
                )))
                .bind(user_id)
                .bind(limit)
                .bind(offset)
                .fetch_all(&self.pool)
                .await?
            }
        };
        Ok(rows.into_iter().map(RowV1::into_watch_v1).collect())
    }
}

#[cfg(test)]
#[path = "history_v1_tests.rs"]
mod tests;
