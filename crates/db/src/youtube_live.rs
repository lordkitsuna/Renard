//! YouTube streams that are live right now (lib-6), from each channel's
//! Live tab: written by the feed refresher and its live check, read by
//! `/x/feed` (kind `live`) and `/x/live`.

use std::collections::HashMap;

use crate::Db;
use crate::DbError;

/// One live stream as a Live tab answer shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct YoutubeLiveItem {
    /// The stream's video id.
    pub video_id: String,
    /// The stream title.
    pub title: Option<String>,
    /// Current viewers, when shown.
    pub viewers: Option<i64>,
    /// The stream's thumbnail (upstream, not proxied).
    pub thumbnail_url: Option<String>,
}

/// One stored live stream.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct YoutubeLiveRow {
    /// The channel id.
    pub channel_id: String,
    /// The stream's video id.
    pub video_id: String,
    /// The stream title.
    pub title: Option<String>,
    /// Current viewers, when shown.
    pub viewers: Option<i64>,
    /// The stream's thumbnail (upstream).
    pub thumbnail_url: Option<String>,
    /// When Renard first saw the stream live, epoch milliseconds.
    pub started_ms: i64,
    /// The channel's display name (subscription or `channel_meta`); only
    /// filled by [`Db::youtube_live_for_user`].
    pub name: Option<String>,
    /// The channel's avatar; only filled by [`Db::youtube_live_for_user`].
    pub avatar_url: Option<String>,
}

impl Db {
    /// Replaces `channel_id`'s live streams with `live` (an empty list: the
    /// channel is not live). A stream already stored keeps its first-seen
    /// start; a new one starts at `now_ms`.
    pub async fn replace_youtube_live(
        &self,
        channel_id: &str,
        live: &[YoutubeLiveItem],
        now_ms: i64,
    ) -> Result<(), DbError> {
        let mut tx = self.pool.begin().await?;
        let ids: Vec<String> = live.iter().map(|item| item.video_id.clone()).collect();
        sqlx::query("DELETE FROM youtube_live WHERE channel_id = $1 AND NOT (video_id = ANY($2))")
            .bind(channel_id)
            .bind(&ids)
            .execute(&mut *tx)
            .await?;
        for item in live {
            sqlx::query(
                "INSERT INTO youtube_live \
                 (channel_id, video_id, title, viewers, thumbnail_url, started_ms, updated_at) \
                 VALUES ($1, $2, $3, $4, $5, $6, now()) \
                 ON CONFLICT (channel_id, video_id) DO UPDATE SET \
                 title = COALESCE(EXCLUDED.title, youtube_live.title), \
                 viewers = EXCLUDED.viewers, \
                 thumbnail_url = COALESCE(EXCLUDED.thumbnail_url, youtube_live.thumbnail_url), \
                 updated_at = now()",
            )
            .bind(channel_id)
            .bind(&item.video_id)
            .bind(&item.title)
            .bind(item.viewers)
            .bind(&item.thumbnail_url)
            .bind(now_ms)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// The stored live streams among `video_ids`, by video id.
    pub async fn youtube_live_by_video(
        &self,
        video_ids: &[String],
    ) -> Result<HashMap<String, YoutubeLiveRow>, DbError> {
        if video_ids.is_empty() {
            return Ok(HashMap::new());
        }
        let rows: Vec<YoutubeLiveRow> = sqlx::query_as(
            "SELECT l.channel_id, l.video_id, l.title, l.viewers, l.thumbnail_url, l.started_ms, \
             NULL::text AS name, NULL::text AS avatar_url \
             FROM youtube_live l WHERE l.video_id = ANY($1)",
        )
        .bind(video_ids)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|row| (row.video_id.clone(), row))
            .collect())
    }

    /// The live streams of the user's YouTube subscriptions, busiest first,
    /// with the channel's name and avatar.
    pub async fn youtube_live_for_user(
        &self,
        user_id: uuid::Uuid,
    ) -> Result<Vec<YoutubeLiveRow>, DbError> {
        let rows: Vec<YoutubeLiveRow> = sqlx::query_as(
            "SELECT l.channel_id, l.video_id, l.title, l.viewers, l.thumbnail_url, l.started_ms, \
             COALESCE(m.name, s.name) AS name, COALESCE(m.avatar_url, s.avatar_url) AS avatar_url \
             FROM youtube_live l \
             JOIN subscriptions s ON s.user_id = $1 AND s.service = 'youtube' \
                 AND s.channel_id = l.channel_id \
             LEFT JOIN channel_meta m ON m.service = 'youtube' AND m.channel_id = l.channel_id \
             ORDER BY l.viewers DESC NULLS LAST, l.started_ms",
        )
        .bind(user_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }

    /// The channels whose Live tab the live check should read: every channel
    /// with a stored live stream, and every channel with an item dated
    /// between `before_ms` ago and `ahead_ms` from `now_ms` (feed rows carry
    /// no upcoming mark, so a fresh upload counts too). Live channels come
    /// first, then the item nearest now (fix-live-order: the list was cut
    /// at `limit` in channel-id order, which could drop live channels).
    pub async fn youtube_live_watch_list(
        &self,
        now_ms: i64,
        before_ms: i64,
        ahead_ms: i64,
        limit: i64,
    ) -> Result<Vec<String>, DbError> {
        let rows: Vec<(String,)> = sqlx::query_as(
            "SELECT channel_id FROM ( \
               SELECT channel_id, 0 AS rank, 0::bigint AS distance FROM youtube_live \
               UNION ALL \
               SELECT channel_id, 1, abs(uploaded_ms - $4) FROM feed_items \
               WHERE service = 'youtube' AND uploaded_ms BETWEEN $1 AND $2 \
             ) candidates \
             GROUP BY channel_id \
             ORDER BY min(rank), min(distance), channel_id LIMIT $3",
        )
        .bind(now_ms - before_ms)
        .bind(now_ms + ahead_ms)
        .bind(limit)
        .bind(now_ms)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(|(id,)| id).collect())
    }
}

#[cfg(test)]
#[path = "youtube_live_tests.rs"]
mod tests;
