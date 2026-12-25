//! The /x/feed store: the user's feed items in discovery order.

use serde_json::Value;
use sqlx::{FromRow, Postgres, QueryBuilder};
use time::OffsetDateTime;

use crate::{Db, DbError};

/// One /x/feed item: a stored feed row plus when it was discovered.
#[derive(Debug, Clone, PartialEq, FromRow)]
pub struct XFeedItem {
    /// The service the item belongs to.
    pub service: String,
    /// The channel the item belongs to.
    pub channel_id: String,
    /// The video the feed item is about.
    pub video_id: String,
    /// The upload timestamp in milliseconds since epoch.
    pub uploaded_ms: i64,
    /// When the item was first discovered.
    pub discovered_at: OffsetDateTime,
    /// The stored item payload.
    pub payload: Value,
}

/// A discovered_at/service/video_id cursor for /x/feed paging.
#[derive(Debug, Clone, PartialEq)]
pub struct XFeedCursor {
    /// The item's discovered_at.
    pub discovered_at: OffsetDateTime,
    /// The item's service.
    pub service: String,
    /// The item's video id.
    pub video_id: String,
}

/// An uploaded_ms/service/video_id cursor for the newest-first feed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedBefore {
    /// The item's upload time in milliseconds since epoch.
    pub uploaded_ms: i64,
    /// The item's service.
    pub service: String,
    /// The item's video id.
    pub video_id: String,
}

/// What the newest-first feed shows.
#[derive(Debug, Clone, Default)]
pub struct NewestFeedQuery {
    /// Only items after this one in the newest-first order.
    pub before: Option<FeedBefore>,
    /// Only these YouTube channels (a subscription group).
    pub youtube_channels: Option<Vec<String>>,
    /// Only this service's items (`youtube` or `twitch`); all when `None`
    /// (twitch-feed-1).
    pub service: Option<String>,
    /// Leave out YouTube videos in the user's watch history.
    pub hide_watched: bool,
    /// The page size.
    pub limit: u32,
}

/// The shape of a /x/subscriptions row.
#[derive(Debug, Clone, PartialEq, FromRow)]
pub struct XSubscription {
    /// The service the subscription is for.
    pub service: String,
    /// The channel id.
    pub channel_id: String,
    /// The channel name, if captured.
    pub name: Option<String>,
    /// The channel avatar URL, if captured.
    pub avatar_url: Option<String>,
    /// When the channel was found gone, or null when it is still there.
    pub gone_since: Option<OffsetDateTime>,
    /// The Twitch login of a follow, or null for YouTube subscriptions.
    pub handle: Option<String>,
}

impl Db {
    /// The user's /x/feed items in discovery order, strictly after `cursor`.
    ///
    /// `since` bounds discovered_at from below; `channels`, when non-empty,
    /// restricts the channels served.
    pub async fn x_feed(
        &self,
        user_id: uuid::Uuid,
        channels: &[(String, String)],
        since: Option<OffsetDateTime>,
        cursor: Option<XFeedCursor>,
        limit: u32,
    ) -> Result<Vec<XFeedItem>, DbError> {
        let mut builder = QueryBuilder::<Postgres>::new(
            "SELECT service, channel_id, video_id, uploaded_ms, discovered_at, payload \
             FROM feed_items \
             WHERE (service, channel_id) IN \
                 (SELECT service, channel_id FROM subscriptions WHERE user_id = ",
        );
        builder.push_bind(user_id);
        builder.push(")");
        if let Some(since) = since {
            builder.push(" AND discovered_at > ");
            builder.push_bind(since);
        }
        if let Some(cursor) = cursor {
            builder.push(" AND (discovered_at, service, video_id) > (");
            builder.push_bind(cursor.discovered_at);
            builder.push(", ");
            builder.push_bind(&cursor.service);
            builder.push(", ");
            builder.push_bind(&cursor.video_id);
            builder.push(")");
        }
        if !channels.is_empty() {
            builder.push(" AND (service, channel_id) IN (");
            for (index, (service, channel_id)) in channels.iter().enumerate() {
                if index > 0 {
                    builder.push(", ");
                }
                builder.push("(");
                builder.push_bind(service.clone());
                builder.push(", ");
                builder.push_bind(channel_id.clone());
                builder.push(")");
            }
            builder.push(")");
        }
        builder.push(" ORDER BY discovered_at, service, video_id LIMIT ");
        builder.push_bind(limit as i64);
        let rows = builder
            .build_query_as::<XFeedItem>()
            .fetch_all(&self.pool)
            .await?;
        Ok(rows)
    }

    /// The user's feed items, newest upload first.
    pub async fn newest_feed(
        &self,
        user_id: uuid::Uuid,
        query: &NewestFeedQuery,
    ) -> Result<Vec<XFeedItem>, DbError> {
        let mut builder = QueryBuilder::<Postgres>::new(
            "SELECT service, channel_id, video_id, uploaded_ms, discovered_at, payload \
             FROM feed_items f \
             WHERE (service, channel_id) IN \
                 (SELECT service, channel_id FROM subscriptions WHERE user_id = ",
        );
        builder.push_bind(user_id);
        builder.push(")");
        if let Some(before) = &query.before {
            // Newest first, then by service and id: "after" this item is
            // older, or as old and later in the tie-break.
            builder.push(" AND uploaded_ms <= ");
            builder.push_bind(before.uploaded_ms);
            builder.push(" AND (uploaded_ms < ");
            builder.push_bind(before.uploaded_ms);
            builder.push(" OR (service, video_id) > (");
            builder.push_bind(&before.service);
            builder.push(", ");
            builder.push_bind(&before.video_id);
            builder.push("))");
        }
        if let Some(channels) = &query.youtube_channels {
            builder.push(" AND service = 'youtube' AND channel_id = ANY(");
            builder.push_bind(channels);
            builder.push(")");
        }
        if let Some(service) = &query.service {
            builder.push(" AND service = ");
            builder.push_bind(service);
        }
        if query.hide_watched {
            builder.push(
                " AND NOT (service = 'youtube' AND EXISTS \
                 (SELECT 1 FROM watch_history h WHERE h.service = 'youtube' \
                  AND h.video_id = f.video_id AND h.user_id = ",
            );
            builder.push_bind(user_id);
            builder.push("))");
        }
        builder.push(" ORDER BY uploaded_ms DESC, service, video_id LIMIT ");
        builder.push_bind(i64::from(query.limit));
        Ok(builder
            .build_query_as::<XFeedItem>()
            .fetch_all(&self.pool)
            .await?)
    }

    /// The cursor of the user's most recently discovered feed item: what
    /// [`Db::x_feed`] continues from to return only later discoveries.
    pub async fn latest_feed_cursor(
        &self,
        user_id: uuid::Uuid,
    ) -> Result<Option<XFeedCursor>, DbError> {
        let row = sqlx::query_as::<_, (OffsetDateTime, String, String)>(
            "SELECT discovered_at, service, video_id FROM feed_items \
             WHERE (service, channel_id) IN \
                 (SELECT service, channel_id FROM subscriptions WHERE user_id = $1) \
             ORDER BY discovered_at DESC, service DESC, video_id DESC LIMIT 1",
        )
        .bind(user_id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(|(discovered_at, service, video_id)| XFeedCursor {
            discovered_at,
            service,
            video_id,
        }))
    }

    /// The stored feed items named by `(service, channel_id, video_id)`
    /// keys, limited to channels the user subscribes to (lib-5, the batch
    /// item lookup). Unknown keys are simply absent.
    pub async fn x_feed_items_by_keys(
        &self,
        user_id: uuid::Uuid,
        keys: &[(String, String, String)],
    ) -> Result<Vec<XFeedItem>, DbError> {
        if keys.is_empty() {
            return Ok(Vec::new());
        }
        let mut builder = QueryBuilder::<Postgres>::new(
            "SELECT service, channel_id, video_id, uploaded_ms, discovered_at, payload \
             FROM feed_items \
             WHERE (service, channel_id) IN \
                 (SELECT service, channel_id FROM subscriptions WHERE user_id = ",
        );
        builder.push_bind(user_id);
        builder.push(") AND (service, channel_id, video_id) IN (");
        for (index, (service, channel_id, video_id)) in keys.iter().enumerate() {
            if index > 0 {
                builder.push(", ");
            }
            builder.push("(");
            builder.push_bind(service.clone());
            builder.push(", ");
            builder.push_bind(channel_id.clone());
            builder.push(", ");
            builder.push_bind(video_id.clone());
            builder.push(")");
        }
        builder.push(") ORDER BY discovered_at, service, video_id");
        let rows = builder
            .build_query_as::<XFeedItem>()
            .fetch_all(&self.pool)
            .await?;
        Ok(rows)
    }

    /// The user's subscriptions with their gone_since, for /x/subscriptions.
    pub async fn x_subscriptions(
        &self,
        user_id: uuid::Uuid,
    ) -> Result<Vec<XSubscription>, DbError> {
        let rows = sqlx::query_as::<_, XSubscription>(
            "SELECT s.service, s.channel_id, s.name, s.avatar_url, cfs.gone_since, \
                s.handle \
             FROM subscriptions s \
             LEFT JOIN channel_feed_state cfs \
                 ON cfs.service = s.service AND cfs.channel_id = s.channel_id \
             WHERE s.user_id = $1 \
             ORDER BY s.created_at, s.channel_id",
        )
        .bind(user_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }
}

#[cfg(test)]
#[path = "x_feed_tests.rs"]
mod tests;
