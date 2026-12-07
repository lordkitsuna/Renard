//! Instance-wide row counts for the admin overview (admin-metrics-1).

use sqlx::FromRow;

use crate::Db;
use crate::DbError;

/// How much this instance stores; every field is a row count except
/// `database_bytes`.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct InstanceCounts {
    /// Accounts.
    pub users: i64,
    /// Live sign-in sessions (not yet expired).
    pub sessions: i64,
    /// YouTube channel subscriptions.
    pub youtube_subscriptions: i64,
    /// Twitch follows.
    pub twitch_follows: i64,
    /// Channels the feed refresher tracks.
    pub tracked_channels: i64,
    /// Stored feed items.
    pub feed_items: i64,
    /// Own playlists.
    pub playlists: i64,
    /// Videos in own playlists.
    pub playlist_videos: i64,
    /// Watch history entries.
    pub watch_history: i64,
    /// API keys.
    pub api_keys: i64,
    /// The database's size on disk, in bytes.
    pub database_bytes: i64,
}

impl Db {
    /// The instance-wide counts (one query).
    pub async fn instance_counts(&self) -> Result<InstanceCounts, DbError> {
        Ok(sqlx::query_as::<_, InstanceCounts>(
            "SELECT \
                (SELECT count(*) FROM users) AS users, \
                (SELECT count(*) FROM sessions WHERE expires_at > now()) AS sessions, \
                (SELECT count(*) FROM subscriptions WHERE service = 'youtube') \
                    AS youtube_subscriptions, \
                (SELECT count(*) FROM subscriptions WHERE service = 'twitch') AS twitch_follows, \
                (SELECT count(*) FROM channel_feed_state) AS tracked_channels, \
                (SELECT count(*) FROM feed_items) AS feed_items, \
                (SELECT count(*) FROM playlists) AS playlists, \
                (SELECT count(*) FROM playlist_videos) AS playlist_videos, \
                (SELECT count(*) FROM watch_history) AS watch_history, \
                (SELECT count(*) FROM api_keys) AS api_keys, \
                pg_database_size(current_database()) AS database_bytes",
        )
        .fetch_one(&self.pool)
        .await?)
    }
}

#[cfg(test)]
#[path = "instance_counts_tests.rs"]
mod tests;
