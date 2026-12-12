//! The live state of followed Twitch channels, written by the live poller
//! (step sources-2b2b). `twitch_live` holds one row per currently live
//! channel — the row exists only while the stream is live — and each stream
//! appends exactly one item to `feed_items` (video_id `live-<started_ms>`),
//! which is what makes "went live" appear in the internal feed and RSS.
//!
//! This module deliberately knows nothing about the Twitch API: the poller
//! hands it the answers it got for the followed channels (as
//! [`TwitchLiveStatus`]), plus the fallback logins from the subscriptions.
//! Missing answers never wipe the stored state: a missing title falls back to
//! the stored one (then "Live"), missing viewers to the stored one (then 0),
//! and a missing start timestamp to the stored one (then this round's time),
//! so a stream that has already begun is never reported as just started.

use std::collections::HashMap;

use sqlx::PgPool;
use sqlx::postgres::PgConnection;
use uuid::Uuid;

use crate::error::DbError;

/// The service key of Twitch follows in `subscriptions`.
const TWITCH_SERVICE: &str = "twitch";

/// A followed Twitch channel the poller can ask about: its id and the login
/// (channel handle) stored with the follow. `twitch_follow_channels` returns
/// one entry per distinct channel id, so the poller asks once per channel no
/// matter how many users follow it.
#[derive(Clone, Debug, sqlx::FromRow)]
pub struct TwitchFollow {
    pub channel_id: String,
    pub login: String,
}

/// How long one live state of one channel is stored for: the full row of
/// `twitch_live` plus the channel's follow title where one is joined.
#[derive(Clone, Debug, sqlx::FromRow)]
pub struct TwitchLiveRow {
    pub channel_id: String,
    pub login: String,
    pub name: String,
    pub title: String,
    pub viewers: i64,
    pub started_ms: i64,
    /// The channel's avatar URL (lib-4).
    pub avatar_url: Option<String>,
    /// The stream's game or category (lib-4).
    pub game: Option<String>,
}

/// One channel's answer of one polling round, the way the poller parsed it.
/// The optional fields are missing answers: the round keeps what it already
/// stored for them instead of overwriting with defaults.
#[derive(Clone, Debug, Default)]
pub struct TwitchLiveStatus {
    pub channel_id: String,
    pub live: bool,
    pub title: Option<String>,
    pub viewers: Option<i64>,
    pub started_ms: Option<i64>,
    /// Display name, avatar and game, when the answer carried them (lib-4).
    pub name: Option<String>,
    pub avatar_url: Option<String>,
    pub game: Option<String>,
}

/// The Twitch channels that can be asked for their live state, one row per
/// distinct channel id that at least one user follows with a non-empty
/// handle. Follows without a handle are skipped: they cannot be asked for.
pub async fn twitch_follow_channels(pool: &PgPool) -> Result<Vec<TwitchFollow>, DbError> {
    let sql = "SELECT DISTINCT ON (s.channel_id) s.channel_id, s.handle AS login \
               FROM subscriptions s \
               WHERE s.service = $1 AND COALESCE(s.handle, '') <> '' \
               ORDER BY s.channel_id";
    let rows = sqlx::query_as::<_, TwitchFollow>(sql)
        .bind(TWITCH_SERVICE)
        .fetch_all(pool)
        .await?;
    Ok(rows)
}

/// The live state of every channel this user follows, busiest stream first —
/// the body data of `/x/live` and of the web "Live now" strip. The channel's
/// follow title comes along as `name` (the join is on the user's own
/// subscription, so a channel followed by nobody else never appears here).
pub async fn twitch_live_for_user(
    pool: &PgPool,
    user_id: Uuid,
) -> Result<Vec<TwitchLiveRow>, DbError> {
    let sql = "SELECT l.channel_id, l.login, l.title, l.viewers, l.started_ms, \
               COALESCE(l.display_name, s.name, l.login) AS name, l.avatar_url, l.game \
               FROM twitch_live l JOIN subscriptions s \
                 ON s.user_id = $1 AND s.service = $2 AND s.channel_id = l.channel_id \
               ORDER BY l.viewers DESC";
    let rows = sqlx::query_as::<_, TwitchLiveRow>(sql)
        .bind(user_id)
        .bind(TWITCH_SERVICE)
        .fetch_all(pool)
        .await?;
    Ok(rows)
}

/// Which of the given channels are live right now, with the current live
/// session (login, title, viewers, start) of each. The internal feed uses
/// this to mark its Twitch items (kind `live`, viewers) without pulling the
/// whole live table; `/x/subscriptions` only reads `channel_id`. An empty
/// channel list asks the database nothing.
pub async fn twitch_live_flags(
    pool: &PgPool,
    channel_ids: &[String],
) -> Result<Vec<TwitchLiveRow>, DbError> {
    if channel_ids.is_empty() {
        return Ok(Vec::new());
    }
    let sql = "SELECT channel_id, login, title, viewers, started_ms, \
               COALESCE(display_name, '') AS name, avatar_url, game \
               FROM twitch_live WHERE channel_id = ANY($1)";
    let rows = sqlx::query_as::<_, TwitchLiveRow>(sql)
        .bind(channel_ids)
        .fetch_all(pool)
        .await?;
    Ok(rows)
}

/// Applies one polling round in the poller's transaction.
///
/// For every status: when the channel is live, the live row is inserted or
/// updated and a missing answer falls back to the stored state (then to
/// `fallback_logins`, then to the defaults); when the same `started_ms` is
/// already stored the stream continues and no feed item is written, and a
/// different `started_ms` — or no stored row — is a new stream and appends
/// exactly one feed item (`ON CONFLICT DO NOTHING`, so a retry is harmless).
/// When the channel is offline the live row is deleted; the feed items stay.
///
/// The caller owns `tx`: a failed round must not commit, so the poller drops
/// the transaction and keeps the previous state.
pub async fn twitch_apply_round(
    tx: &mut PgConnection,
    statuses: &[TwitchLiveStatus],
    fallback_logins: &HashMap<String, String>,
    now_ms: i64,
) -> Result<(), DbError> {
    for status in statuses {
        if !status.live {
            let sql = "DELETE FROM twitch_live WHERE channel_id = $1";
            sqlx::query(sql)
                .bind(&status.channel_id)
                .execute(&mut *tx)
                .await?;
            continue;
        }

        let sql = "SELECT title, viewers, started_ms FROM twitch_live WHERE channel_id = $1";
        let stored: Option<(Option<String>, Option<i64>, Option<i64>)> = sqlx::query_as(sql)
            .bind(&status.channel_id)
            .fetch_optional(&mut *tx)
            .await?;
        let was_live = stored.is_some();

        let login = fallback_logins
            .get(&status.channel_id)
            .filter(|login| !login.is_empty())
            .cloned()
            .unwrap_or_else(|| status.channel_id.clone());
        let title = status
            .title
            .clone()
            .or_else(|| stored.as_ref().and_then(|row| row.0.clone()))
            .unwrap_or_else(|| "Live".to_string());
        let viewers = status
            .viewers
            .or_else(|| stored.as_ref().and_then(|row| row.1))
            .unwrap_or(0);
        let started = status
            .started_ms
            .or_else(|| stored.as_ref().and_then(|row| row.2))
            .unwrap_or(now_ms);

        if was_live {
            // The channel already has a live row. Update it; only a different
            // start means a new stream, and that case still has to insert the
            // feed item below, so remember it first.
            let same_stream = stored.is_some_and(|row| row.2 == Some(started));
            let sql = "UPDATE twitch_live SET login = $1, title = $2, viewers = $3, \
                       started_ms = $4, updated_at = now(), \
                       display_name = COALESCE($6, display_name), \
                       avatar_url = COALESCE($7, avatar_url), game = COALESCE($8, game) \
                       WHERE channel_id = $5";
            sqlx::query(sql)
                .bind(&login)
                .bind(&title)
                .bind(viewers)
                .bind(started)
                .bind(&status.channel_id)
                .bind(&status.name)
                .bind(&status.avatar_url)
                .bind(&status.game)
                .execute(&mut *tx)
                .await?;
            if same_stream {
                continue;
            }
        } else {
            let sql = "INSERT INTO twitch_live (channel_id, login, title, viewers, started_ms, \
                       updated_at, display_name, avatar_url, game) \
                       VALUES ($1, $2, $3, $4, $5, now(), $6, $7, $8)";
            sqlx::query(sql)
                .bind(&status.channel_id)
                .bind(&login)
                .bind(&title)
                .bind(viewers)
                .bind(started)
                .bind(&status.name)
                .bind(&status.avatar_url)
                .bind(&status.game)
                .execute(&mut *tx)
                .await?;
        }

        // One item per stream. The item is a plain feed entry of the channel
        // (it is not live on its own — `/x/feed` reads the live state from
        // `twitch_live` again), so its payload only needs the shape
        // `/x/feed` passes through. `ON CONFLICT DO NOTHING` keeps a retried
        // round from appending twice.
        let sql = "INSERT INTO feed_items (service, channel_id, video_id, uploaded_ms, payload) \
                   VALUES ($1, $2, $3, $4, $5) \
                   ON CONFLICT (service, channel_id, video_id) DO NOTHING";
        let video_id = format!("live-{started}");
        // lib-4: the channel's name, avatar, login and game come along, so
        // `/x/feed` can show the broadcast with artwork (it builds the
        // thumbnails from the login when it reads the item).
        let payload = serde_json::json!({
            "type": "stream",
            "title": title,
            "uploaderName": status.name,
            "uploaderAvatar": status.avatar_url,
            "uploaderUrl": format!("/ui/tw/{login}"),
            "login": login,
            "game": status.game,
        });
        sqlx::query(sql)
            .bind(TWITCH_SERVICE)
            .bind(&status.channel_id)
            .bind(&video_id)
            .bind(started)
            .bind(&payload)
            .execute(&mut *tx)
            .await?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "twitch_live_tests.rs"]
mod tests;
