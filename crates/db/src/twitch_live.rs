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
    /// The VOD the stream is being recorded into (lib-5).
    pub vod_id: Option<String>,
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

/// A live row as the round reads it: title, viewers, start, archive VOD.
type StoredLive = (Option<String>, Option<i64>, Option<i64>, Option<String>);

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
            // lib-5: the broadcast's feed item is finished; it keeps the
            // VOD id the live rounds saw, for the VOD lookup to fill in.
            let sql = "DELETE FROM twitch_live WHERE channel_id = $1 \
                       RETURNING started_ms, archive_vod_id";
            let ended: Option<(i64, Option<String>)> = sqlx::query_as(sql)
                .bind(&status.channel_id)
                .fetch_optional(&mut *tx)
                .await?;
            if let Some((started, vod_id)) = ended {
                let patch = serde_json::json!({ "ended": true, "vodId": vod_id });
                merge_item_payload(&mut *tx, &status.channel_id, started, &patch).await?;
            }
            continue;
        }

        let sql = "SELECT title, viewers, started_ms, archive_vod_id FROM twitch_live \
                   WHERE channel_id = $1";
        let stored: Option<StoredLive> = sqlx::query_as(sql)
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
            let same_stream = stored.as_ref().is_some_and(|row| row.2 == Some(started));
            if !same_stream {
                // lib-5: a new stream without an offline round in between
                // finishes the previous broadcast.
                if let Some((_, _, Some(previous), previous_vod)) = &stored {
                    let patch = serde_json::json!({ "ended": true, "vodId": previous_vod });
                    merge_item_payload(&mut *tx, &status.channel_id, *previous, &patch).await?;
                }
                let sql = "UPDATE twitch_live SET archive_vod_id = $1 WHERE channel_id = $2";
                sqlx::query(sql)
                    .bind(&status.vod_id)
                    .bind(&status.channel_id)
                    .execute(&mut *tx)
                    .await?;
            }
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
                if let Some(vod_id) = &status.vod_id {
                    record_vod_id(&mut *tx, &status.channel_id, started, vod_id).await?;
                }
                continue;
            }
        } else {
            let sql = "INSERT INTO twitch_live (channel_id, login, title, viewers, started_ms, \
                       updated_at, display_name, avatar_url, game, archive_vod_id) \
                       VALUES ($1, $2, $3, $4, $5, now(), $6, $7, $8, $9)";
            sqlx::query(sql)
                .bind(&status.channel_id)
                .bind(&login)
                .bind(&title)
                .bind(viewers)
                .bind(started)
                .bind(&status.name)
                .bind(&status.avatar_url)
                .bind(&status.game)
                .bind(&status.vod_id)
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
            "vodId": status.vod_id,
        });
        sqlx::query(sql)
            .bind(TWITCH_SERVICE)
            .bind(&status.channel_id)
            .bind(&video_id)
            .bind(started)
            .bind(&payload)
            .execute(&mut *tx)
            .await?;
        if let Some(vod_id) = &status.vod_id {
            crate::twitch_vods::drop_backfilled_vod(&mut *tx, &status.channel_id, vod_id).await?;
        }
    }
    Ok(())
}

/// Merges `patch` into the payload of the broadcast item `live-<started>`
/// of `channel_id` (lib-5).
async fn merge_item_payload(
    tx: &mut PgConnection,
    channel_id: &str,
    started_ms: i64,
    patch: &serde_json::Value,
) -> Result<(), DbError> {
    let sql = "UPDATE feed_items SET payload = payload || $1 \
               WHERE service = $2 AND channel_id = $3 AND video_id = $4";
    sqlx::query(sql)
        .bind(patch)
        .bind(TWITCH_SERVICE)
        .bind(channel_id)
        .bind(format!("live-{started_ms}"))
        .execute(&mut *tx)
        .await?;
    // twitch-feed-1: the broadcast's own item now names its VOD, so a
    // backfilled copy would list it twice.
    if let Some(vod_id) = patch["vodId"].as_str() {
        crate::twitch_vods::drop_backfilled_vod(&mut *tx, channel_id, vod_id).await?;
    }
    Ok(())
}

/// Stores the VOD id a live round reported on the live row and the
/// broadcast's feed item, once (lib-5).
async fn record_vod_id(
    tx: &mut PgConnection,
    channel_id: &str,
    started_ms: i64,
    vod_id: &str,
) -> Result<(), DbError> {
    let sql = "UPDATE twitch_live SET archive_vod_id = $1 \
               WHERE channel_id = $2 AND archive_vod_id IS DISTINCT FROM $1";
    let changed = sqlx::query(sql)
        .bind(vod_id)
        .bind(channel_id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    if changed > 0 {
        let patch = serde_json::json!({ "vodId": vod_id });
        merge_item_payload(tx, channel_id, started_ms, &patch).await?;
    }
    Ok(())
}

/// A finished Twitch broadcast whose VOD data is still to be looked up.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingVod {
    pub channel_id: String,
    pub video_id: String,
    pub vod_id: String,
    /// Lookups already made (a VOD still processing is retried).
    pub tries: i64,
}

impl crate::Db {
    /// Finished broadcasts with a VOD id and no completed VOD lookup, at
    /// most `max_tries` lookups so far, oldest first (lib-5).
    pub async fn twitch_pending_vods(
        &self,
        max_tries: i64,
        limit: i64,
    ) -> Result<Vec<PendingVod>, DbError> {
        let sql = "SELECT channel_id, video_id, payload->>'vodId', \
                   COALESCE((payload->>'vodTries')::bigint, 0) \
                   FROM feed_items WHERE service = $1 \
                   AND payload->>'ended' = 'true' AND COALESCE(payload->>'vodId', '') <> '' \
                   AND payload->>'vodChecked' IS NULL \
                   AND COALESCE((payload->>'vodTries')::bigint, 0) < $2 \
                   ORDER BY uploaded_ms LIMIT $3";
        let rows: Vec<(String, String, String, i64)> = sqlx::query_as(sql)
            .bind(TWITCH_SERVICE)
            .bind(max_tries)
            .bind(limit)
            .fetch_all(&self.pool)
            .await?;
        Ok(rows
            .into_iter()
            .map(|(channel_id, video_id, vod_id, tries)| PendingVod {
                channel_id,
                video_id,
                vod_id,
                tries,
            })
            .collect())
    }

    /// Merges `patch` into one Twitch feed item's payload (lib-5).
    pub async fn merge_twitch_item(
        &self,
        channel_id: &str,
        video_id: &str,
        patch: &serde_json::Value,
    ) -> Result<(), DbError> {
        let sql = "UPDATE feed_items SET payload = payload || $1 \
                   WHERE service = $2 AND channel_id = $3 AND video_id = $4";
        sqlx::query(sql)
            .bind(patch)
            .bind(TWITCH_SERVICE)
            .bind(channel_id)
            .bind(video_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "twitch_live_tests.rs"]
mod tests;
