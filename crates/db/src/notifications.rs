//! What an app notifies the user about (api-app-4, A7): the channels they
//! chose, and the news from those channels in a span of time.

use sqlx::FromRow;
use time::{Duration, OffsetDateTime};

use crate::{Db, DbError, XFeedItem};

/// A news span ends this long ago, so that a row whose transaction was
/// still open while the span was read falls into the next one.
const SETTLE: Duration = Duration::seconds(10);

/// A video this much older than its discovery is not news: it was found
/// because someone subscribed to its channel.
const NEWS_AGE: Duration = Duration::days(2);

/// What the user wants to hear about one channel.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct ChannelNotifications {
    /// The service the channel belongs to.
    pub service: String,
    /// The channel id.
    pub channel_id: String,
    /// New videos.
    pub uploads: bool,
    /// The start of a live stream.
    pub live: bool,
}

/// The news of a span of time.
#[derive(Debug, Clone, PartialEq)]
pub struct News {
    /// The feed items, newest first.
    pub items: Vec<XFeedItem>,
    /// Where the next span starts.
    pub until: OffsetDateTime,
}

impl Db {
    /// The channels the user wants to hear about.
    pub async fn notification_channels(
        &self,
        user_id: uuid::Uuid,
    ) -> Result<Vec<ChannelNotifications>, DbError> {
        Ok(sqlx::query_as(
            "SELECT service, channel_id, notify_uploads AS uploads, notify_live AS live \
             FROM subscriptions WHERE user_id = $1 AND (notify_uploads OR notify_live) \
             ORDER BY service, channel_id",
        )
        .bind(user_id)
        .fetch_all(&self.pool)
        .await?)
    }

    /// Stores what the user wants to hear about `channels`; channels they
    /// are not subscribed to are skipped.
    pub async fn set_notification_channels(
        &self,
        user_id: uuid::Uuid,
        channels: &[ChannelNotifications],
    ) -> Result<(), DbError> {
        let mut tx = self.pool.begin().await?;
        for channel in channels {
            sqlx::query(
                "UPDATE subscriptions SET notify_uploads = $4, notify_live = $5 \
                 WHERE user_id = $1 AND service = $2 AND channel_id = $3",
            )
            .bind(user_id)
            .bind(&channel.service)
            .bind(&channel.channel_id)
            .bind(channel.uploads)
            .bind(channel.live)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// The videos and live streams that appeared after `since` in the
    /// channels the user chose, at most `limit`. Without `since` there is
    /// no news yet, only the start of the next span.
    pub async fn news(
        &self,
        user_id: uuid::Uuid,
        since: Option<OffsetDateTime>,
        limit: u32,
    ) -> Result<News, DbError> {
        let now: OffsetDateTime = sqlx::query_scalar("SELECT now()")
            .fetch_one(&self.pool)
            .await?;
        let until = now - SETTLE;
        // Asked again within the settling time: the span is still empty.
        let Some(since) = since.filter(|since| *since < until) else {
            return Ok(News {
                items: Vec::new(),
                until: since.map_or(until, |since| since.min(now)),
            });
        };
        // A stream counts while it is live. A YouTube stream may be in the
        // feed long before it starts, so its first sighting counts; a
        // Twitch stream enters the feed when it is first seen.
        let items = sqlx::query_as(
            "SELECT f.service, f.channel_id, f.video_id, f.uploaded_ms, f.discovered_at, \
                 f.payload \
             FROM subscriptions s \
             JOIN feed_items f ON f.service = s.service AND f.channel_id = s.channel_id \
             LEFT JOIN youtube_live y ON f.service = 'youtube' \
                 AND y.channel_id = f.channel_id AND y.video_id = f.video_id \
             LEFT JOIN twitch_live t ON f.service = 'twitch' \
                 AND t.channel_id = f.channel_id AND t.started_ms = f.uploaded_ms \
             WHERE s.user_id = $1 AND ( \
                 (s.notify_live AND y.started_ms > $4 AND y.started_ms <= $5) \
                 OR (s.notify_live AND t.channel_id IS NOT NULL \
                     AND f.discovered_at > $2 AND f.discovered_at <= $3) \
                 OR (s.notify_uploads AND f.service = 'youtube' AND y.video_id IS NULL \
                     AND f.discovered_at > $2 AND f.discovered_at <= $3 \
                     AND f.uploaded_ms <= $5 \
                     AND f.uploaded_ms > extract(epoch FROM f.discovered_at) * 1000 - $6)) \
             ORDER BY f.uploaded_ms DESC, f.service, f.video_id LIMIT $7",
        )
        .bind(user_id)
        .bind(since)
        .bind(until)
        .bind(unix_ms(since))
        .bind(unix_ms(until))
        .bind(NEWS_AGE.whole_seconds() * 1000)
        .bind(i64::from(limit))
        .fetch_all(&self.pool)
        .await?;
        Ok(News { items, until })
    }
}

fn unix_ms(at: OffsetDateTime) -> i64 {
    at.unix_timestamp() * 1000 + i64::from(at.millisecond())
}
