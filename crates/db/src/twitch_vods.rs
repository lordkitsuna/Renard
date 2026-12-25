//! Backfilled Twitch broadcasts (twitch-feed-1): the saved broadcasts of a
//! followed channel that the live poller never saw live (they predate the
//! follow, or Renard was down), stored as feed items `vod-{id}` so the feed
//! lists them with the rest.
//!
//! The poller's own item of a broadcast (`live-{started}`) wins: a VOD it
//! already names is not stored again, the VOD of the stream that is live
//! right now waits until the stream ends (the poller's item covers it), and
//! the poller drops a `vod-{id}` row once it learns that id
//! ([`crate::twitch_live`]).

use crate::error::DbError;

/// The service name of Twitch rows.
const TWITCH_SERVICE: &str = "twitch";

/// How many backfilled broadcasts a channel keeps (one VOD list page).
pub const VOD_ROWS_PER_CHANNEL: i64 = 30;

/// One saved broadcast to store.
#[derive(Clone, Debug, PartialEq)]
pub struct TwitchVodRow {
    /// The numeric VOD id.
    pub vod_id: String,
    /// When the broadcast was published, epoch milliseconds.
    pub uploaded_ms: i64,
    /// The feed payload, in the shape of the poller's items after their
    /// VOD lookup (`vodId`, `vodChecked`, `vodThumbnail`, `duration`, ...).
    pub payload: serde_json::Value,
}

/// The feed item id of a backfilled broadcast.
pub fn vod_item_id(vod_id: &str) -> String {
    format!("vod-{vod_id}")
}

impl crate::Db {
    /// Stores the saved broadcasts of `channel_id` (twitch-feed-1) and trims
    /// the channel's backfilled rows to the newest
    /// [`VOD_ROWS_PER_CHANNEL`]. A row already stored is updated (its
    /// payload merged, so later fields win); a VOD the poller's item names,
    /// or the archive of the stream live now, is skipped. Returns how many
    /// rows were written.
    pub async fn store_twitch_vods(
        &self,
        channel_id: &str,
        rows: &[TwitchVodRow],
    ) -> Result<u64, DbError> {
        let mut transaction = self.pool.begin().await?;
        let mut written = 0;
        for row in rows {
            let sql = "INSERT INTO feed_items (service, channel_id, video_id, uploaded_ms, payload) \
                       SELECT $1, $2, $3, $4, $5 \
                       WHERE NOT EXISTS (SELECT 1 FROM feed_items f \
                           WHERE f.service = $1 AND f.channel_id = $2 \
                           AND f.video_id LIKE 'live-%' AND f.payload->>'vodId' = $6) \
                       AND NOT EXISTS (SELECT 1 FROM twitch_live t \
                           WHERE t.channel_id = $2 AND t.archive_vod_id = $6) \
                       ON CONFLICT (service, channel_id, video_id) DO UPDATE \
                       SET uploaded_ms = EXCLUDED.uploaded_ms, \
                           payload = feed_items.payload || EXCLUDED.payload, \
                           fetched_at = now()";
            written += sqlx::query(sql)
                .bind(TWITCH_SERVICE)
                .bind(channel_id)
                .bind(vod_item_id(&row.vod_id))
                .bind(row.uploaded_ms)
                .bind(&row.payload)
                .bind(&row.vod_id)
                .execute(&mut *transaction)
                .await?
                .rows_affected();
        }
        sqlx::query(
            "DELETE FROM feed_items \
             WHERE service = $1 AND channel_id = $2 AND video_id LIKE 'vod-%' \
               AND ctid NOT IN ( \
                   SELECT ctid FROM feed_items \
                   WHERE service = $1 AND channel_id = $2 AND video_id LIKE 'vod-%' \
                   ORDER BY uploaded_ms DESC, video_id ASC LIMIT $3)",
        )
        .bind(TWITCH_SERVICE)
        .bind(channel_id)
        .bind(VOD_ROWS_PER_CHANNEL)
        .execute(&mut *transaction)
        .await?;
        transaction.commit().await?;
        Ok(written)
    }
}

/// Removes the backfilled row of `vod_id`, once the poller's own item of
/// that broadcast names it.
pub(crate) async fn drop_backfilled_vod(
    connection: &mut sqlx::postgres::PgConnection,
    channel_id: &str,
    vod_id: &str,
) -> Result<(), DbError> {
    sqlx::query("DELETE FROM feed_items WHERE service = $1 AND channel_id = $2 AND video_id = $3")
        .bind(TWITCH_SERVICE)
        .bind(channel_id)
        .bind(vod_item_id(vod_id))
        .execute(&mut *connection)
        .await?;
    Ok(())
}

#[cfg(test)]
#[path = "twitch_vods_tests.rs"]
mod tests;
