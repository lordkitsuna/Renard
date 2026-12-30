//! Per-channel state for the background subscription-feed refresher:
//! which subscribed channels have a state row, when each next refresh
//! is due, and the channel's current refresh interval.

use serde_json::Value;
use sqlx::FromRow;
use sqlx::PgPool;

use crate::Db;
use crate::DbError;

/// Initial refresh interval for a channel, in seconds.
pub const FEED_INTERVAL_INITIAL_SECS: i64 = 1800;
/// Smallest refresh interval for a channel, in seconds.
pub const FEED_INTERVAL_MIN_SECS: i64 = 900;
/// Largest refresh interval for a channel, in seconds.
pub const FEED_INTERVAL_MAX_SECS: i64 = 21600;
/// Refresh interval for a channel once it has been seen gone three or
/// more consecutive times, in seconds (bypasses the normal clamp).
pub const FEED_INTERVAL_GONE_SECS: i64 = 86400;
/// Consecutive gone refreshes before the channel backs off to
/// [`FEED_INTERVAL_GONE_SECS`] and is shown as unavailable.
pub const GONE_THRESHOLD: i64 = 3;
/// Lease added to `next_refresh_at` when a channel is claimed, in seconds.
/// It must outlast the worst-case tick: `ceil(CLAIM_LIMIT / CONCURRENCY)`
/// channels times the per-channel timeout, plus margin, so a crashed
/// refresh cannot hand a channel to another instance mid-tick.
pub const CLAIM_LEASE_SECS: i64 = 900;
/// Bound on the number of channel ids one call may handle.
const MAX_CHANNEL_IDS: usize = 5000;
/// Bound on the channel count one claim call may return.
const MAX_CLAIM_LIMIT: i64 = 500;
/// Bound on the feed items one upsert call may write.
const MAX_FEED_ITEMS: usize = 200;
/// Bound on the channel ids one latest-items call may handle.
const MAX_LATEST_CHANNELS: usize = 500;

/// A channel whose feed refresh is due, claimed for exclusive refresh.
#[derive(Debug, Clone, PartialEq, FromRow)]
pub struct DueChannel {
    /// The channel to refresh.
    pub channel_id: String,
    /// The channel's interval in seconds before this refresh.
    pub interval_secs: i64,
}

/// A stored feed item: one video of a channel's feed. The payload is
/// the item exactly as the feed renders it; the db layer treats it
/// as opaque JSON.
#[derive(Debug, Clone, PartialEq, FromRow)]
pub struct FeedItemRow {
    /// The video the feed item is about.
    pub video_id: String,
    /// The video's upload time in epoch milliseconds (0 if unknown).
    pub uploaded_ms: i64,
    /// The item's payload as the feed renders it (opaque JSON).
    pub payload: Value,
}

/// A stored feed item read back from the store, with its channel.
#[derive(Debug, Clone, PartialEq, FromRow)]
pub struct StoredFeedItem {
    /// The channel the item belongs to.
    pub channel_id: String,
    /// The video the feed item is about.
    pub video_id: String,
    /// The video's upload time in epoch milliseconds (0 if unknown).
    pub uploaded_ms: i64,
    /// The item's payload as the feed renders it (opaque JSON).
    pub payload: Value,
}

/// The interval to schedule the next refresh after one refresh round:
/// a found new video halves the interval (with a floor), a refresh
/// without new video grows it by half (with a cap); the result is
/// always clamped into `[FEED_INTERVAL_MIN_SECS, FEED_INTERVAL_MAX_SECS]`,
/// even for out-of-range input.
pub fn next_interval_secs(current: i64, found_new: bool) -> i64 {
    let next = if found_new {
        current / 2
    } else {
        current.saturating_add(current / 2)
    };
    next.clamp(FEED_INTERVAL_MIN_SECS, FEED_INTERVAL_MAX_SECS)
}

impl Db {
    /// The subscribed channel ids (service youtube), distinct and sorted,
    /// at most `limit` of them (`limit` is clamped into 1..=5000).
    pub async fn list_subscribed_channel_ids(&self, limit: i64) -> Result<Vec<String>, DbError> {
        let limit = limit.clamp(1, MAX_CHANNEL_IDS as i64);
        let rows: Vec<(String,)> = sqlx::query_as(
            "SELECT DISTINCT channel_id \
             FROM subscriptions \
             WHERE service = 'youtube' \
             ORDER BY channel_id LIMIT $1",
        )
        .bind(limit)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(|(channel_id,)| channel_id).collect())
    }

    /// Insert a feed-state row for every channel id that has none,
    /// spreading the first refresh over the initial interval at random.
    /// Returns the number of rows inserted; at most 5000 ids per call.
    pub async fn ensure_channel_feed_state(&self, channel_ids: &[String]) -> Result<u64, DbError> {
        if channel_ids.is_empty() {
            return Ok(0);
        }
        if channel_ids.len() > MAX_CHANNEL_IDS {
            return Err(DbError::InvalidInput("too many channel ids"));
        }
        let ids: Vec<&str> = channel_ids.iter().map(String::as_str).collect();
        let result = sqlx::query(
            "INSERT INTO channel_feed_state (service, channel_id, next_refresh_at) \
             SELECT 'youtube', channel_id, \
                    now() + random() * $2::bigint * interval '1 second' \
             FROM unnest($1::text[]) AS channel_id \
             ON CONFLICT (service, channel_id) DO NOTHING",
        )
        .bind(&ids)
        .bind(FEED_INTERVAL_INITIAL_SECS)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected())
    }

    /// Claim the due channels for refresh: sets each claimed row's
    /// `next_refresh_at` 15 minutes ahead as a lease (a crashed refresh
    /// retries after it) and returns the claimed channels in
    /// `channel_id` order, at most `limit` of them (clamped into 1..=500).
    pub async fn claim_due_channels(&self, limit: i64) -> Result<Vec<DueChannel>, DbError> {
        let limit = limit.clamp(1, MAX_CLAIM_LIMIT);
        let due: Vec<DueChannel> = sqlx::query_as(
            "UPDATE channel_feed_state \
             SET next_refresh_at = now() + $2::bigint * interval '1 second' \
             WHERE (service, channel_id) IN ( \
                 SELECT service, channel_id \
                 FROM channel_feed_state \
                 WHERE service = 'youtube' AND next_refresh_at <= now() \
                 ORDER BY next_refresh_at LIMIT $1 FOR UPDATE SKIP LOCKED) \
             RETURNING channel_id, interval_secs",
        )
        .bind(limit)
        .bind(CLAIM_LEASE_SECS)
        .fetch_all(&self.pool)
        .await?;
        let mut channels = due;
        channels.sort_by(|a, b| a.channel_id.cmp(&b.channel_id));
        Ok(channels)
    }

    /// Finish one refresh round for a channel: advance the interval by
    /// the rule of [`next_interval_secs`], except that a halved interval
    /// is only floored (a channel back from the gone interval steps down
    /// from it), stamp the refresh (and, when a new video was found, that
    /// time), clear the gone state, and schedule the next refresh with up
    /// to 20% positive jitter.
    /// Returns whether a row was updated.
    pub async fn finish_channel_refresh(
        &self,
        channel_id: &str,
        found_new: bool,
    ) -> Result<bool, DbError> {
        let result = sqlx::query(
            "WITH next_interval AS ( \
                 SELECT CASE WHEN $2 \
                            THEN GREATEST(900, interval_secs / 2) \
                            ELSE LEAST(21600, interval_secs + interval_secs / 2) \
                       END AS secs \
                 FROM channel_feed_state \
                 WHERE service = 'youtube' AND channel_id = $1) \
             UPDATE channel_feed_state \
             SET interval_secs = n.secs, \
                  gone_count = 0, \
                  gone_since = NULL, \
                 last_refresh_at = now(), \
                 last_new_video_at = CASE WHEN $2 THEN now() ELSE last_new_video_at END, \
                 next_refresh_at = now() \
                     + (n.secs * (1 + random() * 0.2))::bigint * interval '1 second' \
             FROM next_interval AS n \
             WHERE channel_feed_state.service = 'youtube' \
               AND channel_feed_state.channel_id = $1",
        )
        .bind(channel_id)
        .bind(found_new)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() > 0)
    }

    /// Record one gone refresh round for a channel (its feed or the
    /// channel itself reported as not found): increment the gone count,
    /// stamp the first gone observation, and, once the channel has been
    /// gone [`GONE_THRESHOLD`] times in a row, hold it at the 24 h
    /// gone interval (bypassing the normal clamp). The next refresh is
    /// scheduled with up to 20% positive jitter, like
    /// [`finish_channel_refresh`]. Returns whether a row was updated.
    pub async fn record_gone_channel(&self, channel_id: &str) -> Result<bool, DbError> {
        let result = sqlx::query(
            "UPDATE channel_feed_state \
              SET gone_count = gone_count + 1, \
                  gone_since = COALESCE(gone_since, now()), \
                  last_refresh_at = now(), \
                  interval_secs = CASE WHEN gone_count + 1 >= $2 \
                                       THEN 86400 ELSE interval_secs END, \
                  next_refresh_at = now() \
                      + (CASE WHEN gone_count + 1 >= $2 \
                              THEN 86400 ELSE interval_secs END \
                          * (1 + random() * 0.2))::bigint * interval '1 second' \
              WHERE service = 'youtube' AND channel_id = $1",
        )
        .bind(channel_id)
        .bind(GONE_THRESHOLD)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() > 0)
    }

    /// The channel ids (service youtube) that are considered gone, among
    /// the given ids: their gone count is at least [`GONE_THRESHOLD`].
    pub async fn gone_channel_ids(&self, channel_ids: &[String]) -> Result<Vec<String>, DbError> {
        if channel_ids.is_empty() {
            return Ok(Vec::new());
        }
        let ids: Vec<&str> = channel_ids.iter().map(String::as_str).collect();
        let rows: Vec<(String,)> = sqlx::query_as(
            "SELECT channel_id \
             FROM channel_feed_state \
             WHERE service = 'youtube' AND gone_count >= $2 \
               AND channel_id = ANY($1::text[])",
        )
        .bind(&ids)
        .bind(GONE_THRESHOLD)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(|(channel_id,)| channel_id).collect())
    }

    /// Delete the feed-state rows (service youtube) whose channel is no
    /// longer subscribed by anyone; returns the number of rows deleted.
    pub async fn delete_unsubscribed_feed_state(&self) -> Result<u64, DbError> {
        let result = sqlx::query(
            "DELETE FROM channel_feed_state \
             WHERE service = 'youtube' \
               AND channel_id NOT IN ( \
                   SELECT channel_id FROM subscriptions WHERE service = 'youtube')",
        )
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected())
    }

    /// Store or update the channel's feed items in one transaction:
    /// every item is upserted (replacing its upload time, payload and
    /// fetched_at) and the channel is then trimmed to its newest 50
    /// rows (by uploaded_ms DESC, video_id ASC). Returns the number
    /// of items written (not trimmed); an empty list writes nothing;
    /// more than 200 items is rejected.
    pub async fn upsert_feed_items(
        &self,
        channel_id: &str,
        items: &[FeedItemRow],
    ) -> Result<u64, DbError> {
        if items.is_empty() {
            return Ok(0);
        }
        if items.len() > MAX_FEED_ITEMS {
            return Err(DbError::InvalidInput("too many feed items"));
        }
        let mut transaction = self.pool.begin().await?;
        for item in items {
            sqlx::query(
                "INSERT INTO feed_items (service, channel_id, video_id, uploaded_ms, payload) \
                 VALUES ('youtube', $1, $2, $3, $4) \
                 ON CONFLICT (service, channel_id, video_id) DO UPDATE \
                 SET uploaded_ms = EXCLUDED.uploaded_ms, \
                     payload = EXCLUDED.payload, \
                     fetched_at = now()",
            )
            .bind(channel_id)
            .bind(&item.video_id)
            .bind(item.uploaded_ms)
            .bind(&item.payload)
            .execute(&mut *transaction)
            .await?;
        }
        sqlx::query(
            "DELETE FROM feed_items \
             WHERE service = 'youtube' AND channel_id = $1 \
               AND ctid NOT IN ( \
                   SELECT ctid FROM feed_items \
                   WHERE service = 'youtube' AND channel_id = $1 \
                   ORDER BY uploaded_ms DESC, video_id ASC LIMIT 50)",
        )
        .bind(channel_id)
        .execute(&mut *transaction)
        .await?;
        transaction.commit().await?;
        Ok(items.len() as u64)
    }

    /// The stored video ids of a channel, in video_id order.
    pub async fn list_feed_video_ids(&self, channel_id: &str) -> Result<Vec<String>, DbError> {
        let rows: Vec<(String,)> = sqlx::query_as(
            "SELECT video_id \
             FROM feed_items \
             WHERE service = 'youtube' AND channel_id = $1 \
             ORDER BY video_id ASC",
        )
        .bind(channel_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(|(video_id,)| video_id).collect())
    }

    /// The newest `per_channel` feed items (clamped into 1..=100) for
    /// each of the given channels, at most 500 ids per call; the
    /// result is ordered by uploaded_ms DESC, then channel_id, then
    /// video_id. An empty id list reads nothing.
    pub async fn latest_feed_items(
        &self,
        channel_ids: &[String],
        per_channel: i64,
    ) -> Result<Vec<StoredFeedItem>, DbError> {
        if channel_ids.is_empty() {
            return Ok(vec![]);
        }
        if channel_ids.len() > MAX_LATEST_CHANNELS {
            return Err(DbError::InvalidInput("too many channel ids"));
        }
        let per_channel = per_channel.clamp(1, 100);
        let ids: Vec<&str> = channel_ids.iter().map(String::as_str).collect();
        let rows: Vec<StoredFeedItem> = sqlx::query_as(
            "WITH ranked AS ( \
                 SELECT channel_id, video_id, uploaded_ms, payload, \
                        row_number() OVER ( \
                            PARTITION BY channel_id \
                            ORDER BY uploaded_ms DESC, video_id ASC) AS row_rank \
                 FROM feed_items \
                 WHERE service = 'youtube' AND channel_id = ANY($1)) \
             SELECT channel_id, video_id, uploaded_ms, payload \
             FROM ranked WHERE row_rank <= $2 \
             ORDER BY uploaded_ms DESC, channel_id ASC, video_id ASC",
        )
        .bind(&ids)
        .bind(per_channel)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }

    /// The newest `limit` feed items (clamped into 1..=1000) across all
    /// the given channels together, at most 500 ids per call; ordered by
    /// uploaded_ms DESC, then channel_id, then video_id. An empty id list
    /// reads nothing.
    pub async fn newest_feed_items(
        &self,
        channel_ids: &[String],
        limit: i64,
    ) -> Result<Vec<StoredFeedItem>, DbError> {
        if channel_ids.is_empty() {
            return Ok(vec![]);
        }
        if channel_ids.len() > MAX_LATEST_CHANNELS {
            return Err(DbError::InvalidInput("too many channel ids"));
        }
        let limit = limit.clamp(1, 1000);
        let ids: Vec<&str> = channel_ids.iter().map(String::as_str).collect();
        let rows: Vec<StoredFeedItem> = sqlx::query_as(
            "SELECT channel_id, video_id, uploaded_ms, payload \
             FROM feed_items \
             WHERE service = 'youtube' AND channel_id = ANY($1) \
             ORDER BY uploaded_ms DESC, channel_id ASC, video_id ASC \
             LIMIT $2",
        )
        .bind(&ids)
        .bind(limit)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }

    /// Delete feed items fetched more than `max_age_secs` ago; the
    /// number of rows removed. A non-positive age removes nothing.
    pub async fn delete_feed_items_older_than(&self, max_age_secs: i64) -> Result<u64, DbError> {
        if max_age_secs <= 0 {
            return Ok(0);
        }
        let result = sqlx::query(
            "DELETE FROM feed_items \
             WHERE service = 'youtube' AND fetched_at < now() - ($1 * interval '1 second')",
        )
        .bind(max_age_secs)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected())
    }
}

/// The subset of `channel_ids` whose `channel_feed_state` row (service
/// youtube) has a `last_refresh_at` within the last `max_age_secs`
/// seconds, i.e. the channels whose stored feed the read path may
/// trust, in ascending channel-id order. Empty input or a non-positive
/// `max_age_secs` returns empty; at most 500 ids per call.
pub async fn recently_refreshed_channel_ids(
    pool: &PgPool,
    channel_ids: &[String],
    max_age_secs: i64,
) -> Result<Vec<String>, DbError> {
    if channel_ids.is_empty() {
        return Ok(vec![]);
    }
    if channel_ids.len() > MAX_LATEST_CHANNELS {
        return Err(DbError::InvalidInput("too many channel ids"));
    }
    if max_age_secs <= 0 {
        return Ok(vec![]);
    }
    let ids: Vec<&str> = channel_ids.iter().map(String::as_str).collect();
    let rows: Vec<(String,)> = sqlx::query_as(
        "SELECT channel_id \
         FROM channel_feed_state \
         WHERE service = 'youtube' \
           AND channel_id = ANY($1) \
           AND last_refresh_at IS NOT NULL \
           AND last_refresh_at > now() - ($2 * interval '1 second') \
         ORDER BY channel_id ASC",
    )
    .bind(&ids)
    .bind(max_age_secs)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(|(channel_id,)| channel_id).collect())
}

#[cfg(test)]
#[path = "feed_store_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "feed_items_tests.rs"]
mod feed_items_tests;
