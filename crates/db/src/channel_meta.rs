//! Per-channel display data (lib-3): name, handle, avatar, banner and
//! description, shared by every subscriber of the channel.

use std::collections::HashMap;

use crate::Db;
use crate::DbError;

/// The stored display data of one channel.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChannelMetaRow {
    /// `youtube` or `twitch`.
    pub service: String,
    /// The service's channel id.
    pub channel_id: String,
    /// Display name.
    pub name: Option<String>,
    /// YouTube `@handle` or Twitch login.
    pub handle: Option<String>,
    /// Avatar image URL (upstream, not proxied).
    pub avatar_url: Option<String>,
    /// Banner image URL (upstream, not proxied).
    pub banner_url: Option<String>,
    /// The channel's about text.
    pub description: Option<String>,
}

type MetaTuple = (
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);

impl Db {
    /// Stores a channel's display data, replacing what was there. A `None`
    /// field keeps the stored value: a fetch that lacks a field (a YouTube
    /// listing without a banner) does not erase one seen earlier.
    pub async fn upsert_channel_meta(&self, meta: &ChannelMetaRow) -> Result<(), DbError> {
        sqlx::query(
            "INSERT INTO channel_meta \
             (service, channel_id, name, handle, avatar_url, banner_url, description, fetched_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, now()) \
             ON CONFLICT (service, channel_id) DO UPDATE SET \
             name = COALESCE(EXCLUDED.name, channel_meta.name), \
             handle = COALESCE(EXCLUDED.handle, channel_meta.handle), \
             avatar_url = COALESCE(EXCLUDED.avatar_url, channel_meta.avatar_url), \
             banner_url = COALESCE(EXCLUDED.banner_url, channel_meta.banner_url), \
             description = COALESCE(EXCLUDED.description, channel_meta.description), \
             fetched_at = now()",
        )
        .bind(&meta.service)
        .bind(&meta.channel_id)
        .bind(&meta.name)
        .bind(&meta.handle)
        .bind(&meta.avatar_url)
        .bind(&meta.banner_url)
        .bind(&meta.description)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// The stored display data of `channel_ids` of `service`, by channel id.
    pub async fn channel_meta(
        &self,
        service: &str,
        channel_ids: &[String],
    ) -> Result<HashMap<String, ChannelMetaRow>, DbError> {
        if channel_ids.is_empty() {
            return Ok(HashMap::new());
        }
        let rows: Vec<MetaTuple> = sqlx::query_as(
            "SELECT service, channel_id, name, handle, avatar_url, banner_url, description \
             FROM channel_meta WHERE service = $1 AND channel_id = ANY($2)",
        )
        .bind(service)
        .bind(channel_ids)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(
                |(service, channel_id, name, handle, avatar_url, banner_url, description)| {
                    (
                        channel_id.clone(),
                        ChannelMetaRow {
                            service,
                            channel_id,
                            name,
                            handle,
                            avatar_url,
                            banner_url,
                            description,
                        },
                    )
                },
            )
            .collect())
    }

    /// Subscribed channels of `service` whose display data is missing or
    /// older than `max_age_hours`, oldest first, with their stored handle
    /// (the Twitch login): the background refresh's queue.
    pub async fn stale_channel_meta(
        &self,
        service: &str,
        max_age_hours: i32,
        limit: i64,
    ) -> Result<Vec<(String, Option<String>)>, DbError> {
        let rows: Vec<(String, Option<String>)> = sqlx::query_as(
            "SELECT s.channel_id, max(s.handle) FROM subscriptions s \
             LEFT JOIN channel_meta m ON m.service = s.service AND m.channel_id = s.channel_id \
             WHERE s.service = $1 \
             AND (m.channel_id IS NULL OR m.fetched_at < now() - make_interval(hours => $2)) \
             GROUP BY s.channel_id \
             ORDER BY min(m.fetched_at) NULLS FIRST, s.channel_id LIMIT $3",
        )
        .bind(service)
        .bind(max_age_hours)
        .bind(limit)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }
}

#[cfg(test)]
#[path = "channel_meta_tests.rs"]
mod tests;
