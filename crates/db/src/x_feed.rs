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
