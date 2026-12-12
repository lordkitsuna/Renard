//! The background Twitch live poller (step sources-2b2b). Every tick it asks
//! Twitch whether the followed Twitch channels are live and applies the
//! answers to the `twitch_live` table, appending a feed item when a channel
//! starts streaming. It runs only when a database is configured; with no
//! Twitch follows it asks nothing at all. Any failure leaves the stored live
//! state untouched until a later round answers, so a flaky Twitch never
//! shows a live channel as offline.

use std::collections::HashMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use api::ChannelRef;
use api::Service;
use db::Db;

use crate::logging;

/// The period between two poll rounds.
pub const TWITCH_LIVE_TICK_SECS: u64 = 120;
/// Every this many poll rounds (one hour), stale channel display data is
/// refreshed (lib-3).
pub const META_EVERY_TICKS: u64 = 30;
/// Twitch channel display data older than this is fetched again.
pub const META_MAX_AGE_HOURS: i32 = 24;
/// The most channels refreshed per round (one GQL batch).
const META_LIMIT: i64 = 100;
/// VOD lookups per poll round (lib-5).
const VOD_LIMIT: i64 = 20;
/// Lookups of one VOD before giving up on its artwork: about an hour of
/// poll rounds, enough for Twitch to finish processing a long broadcast.
pub const VOD_MAX_TRIES: i64 = 30;

/// Whether a VOD thumbnail is Twitch's sized template on its CDN; while a
/// VOD is processing Twitch answers a placeholder on another host.
fn usable_vod_template(url: &str) -> bool {
    url.starts_with("https://static-cdn.jtvnw.net/") && url.contains("{width}x{height}")
}

/// Looks up the VOD of up to [`VOD_LIMIT`] finished broadcasts and stores
/// its artwork, length and expiry in the broadcast's feed item (lib-5). A
/// VOD Twitch no longer has is marked gone (the item becomes `ended`); one
/// still processing, or a failed lookup, is tried again next round, up to
/// [`VOD_MAX_TRIES`] times. Returns how many items were finished.
pub async fn resolve_vods_once<S: api::VodInfoSource + Sync>(db: &Db, twitch: &S) -> usize {
    let Ok(pending) = db.twitch_pending_vods(VOD_MAX_TRIES, VOD_LIMIT).await else {
        return 0;
    };
    let mut finished = 0;
    for item in pending {
        let tries = item.tries + 1;
        let last_try = tries >= VOD_MAX_TRIES;
        let patch = match twitch.vod_info(&item.vod_id).await {
            Ok(vod) => {
                let template = vod.thumbnail.filter(|url| usable_vod_template(url));
                if template.is_none() && !last_try {
                    serde_json::json!({ "vodTries": tries })
                } else {
                    finished += 1;
                    serde_json::json!({
                        "vodChecked": true,
                        "vodTries": tries,
                        "vodThumbnail": template,
                        "duration": vod.length_seconds,
                        "vodCreatedMs": vod.created_at_ms,
                        "expiresAt": vod.created_at_ms.map(api::TwitchSource::vod_expires_at),
                    })
                }
            }
            Err(api::SourceError::NotFound) => {
                finished += 1;
                serde_json::json!({ "vodChecked": true, "vodGone": true, "vodTries": tries })
            }
            Err(error) => {
                logging::warn(&format!("twitch vod lookup failed: {error}"));
                if last_try {
                    finished += 1;
                    serde_json::json!({ "vodChecked": true, "vodTries": tries })
                } else {
                    serde_json::json!({ "vodTries": tries })
                }
            }
        };
        if let Err(error) = db
            .merge_twitch_item(&item.channel_id, &item.video_id, &patch)
            .await
        {
            logging::warn(&format!("twitch vod lookup: storing failed: {error}"));
        }
    }
    finished
}

/// Refreshes the display data (name, login, avatar, banner, description)
/// of up to one batch of followed Twitch channels whose stored data is
/// missing or older than [`META_MAX_AGE_HOURS`]. Returns how many were
/// stored; a failed request leaves everything for the next round.
pub async fn refresh_meta_once<S: api::ChannelMetaSource + Sync>(db: &Db, twitch: &S) -> usize {
    let stale = match db
        .stale_channel_meta("twitch", META_MAX_AGE_HOURS, META_LIMIT)
        .await
    {
        Ok(stale) if !stale.is_empty() => stale,
        Ok(_) => return 0,
        Err(error) => {
            logging::warn(&format!("twitch meta: queue lookup failed: {error}"));
            return 0;
        }
    };
    let refs: Vec<ChannelRef> = stale
        .into_iter()
        .map(|(channel_id, login)| ChannelRef {
            service: Service::Twitch,
            id: channel_id,
            login_or_handle: login,
            name: None,
        })
        .collect();
    let metas = match twitch.channel_meta(&refs).await {
        Ok(metas) => metas,
        Err(error) => {
            logging::warn(&format!("twitch meta: lookup failed: {error}"));
            return 0;
        }
    };
    let mut stored = 0;
    for meta in metas {
        let row = db::ChannelMetaRow {
            service: "twitch".to_owned(),
            channel_id: meta.channel_id,
            name: meta.name,
            handle: meta.handle,
            avatar_url: meta.avatar_url,
            banner_url: meta.banner_url,
            description: meta.description,
        };
        if db.upsert_channel_meta(&row).await.is_ok() {
            stored += 1;
        }
    }
    stored
}

/// Runs one poll round: collect the Twitch follows, ask for their live
/// status and apply the answers in one transaction. Errors print and return
/// without touching the stored state; the next tick will try again.
pub async fn poll_once<S: api::Source + Sync>(db: &Db, twitch: &S) {
    let follows = match db::twitch_follow_channels(db.pool()).await {
        Ok(follows) if !follows.is_empty() => follows,
        Ok(_) => return,
        Err(error) => {
            logging::warn(&format!("twitch live poll: follow lookup failed: {error}"));
            return;
        }
    };
    let refs: Vec<ChannelRef> = follows
        .iter()
        .map(|follow| ChannelRef {
            service: Service::Twitch,
            id: follow.channel_id.clone(),
            login_or_handle: Some(follow.login.clone()),
            name: None,
        })
        .collect();
    let fallback_logins: HashMap<String, String> = follows
        .iter()
        .map(|follow| (follow.channel_id.clone(), follow.login.clone()))
        .collect();
    let statuses = match twitch.live_status(&refs).await {
        Ok(statuses) => statuses,
        Err(error) => {
            logging::warn(&format!("twitch live poll: status lookup failed: {error}"));
            return;
        }
    };
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .try_into()
        .unwrap_or(i64::MAX);
    let mut tx = match db.pool().begin().await {
        Ok(tx) => tx,
        Err(error) => {
            logging::warn(&format!("twitch live poll: transaction failed: {error}"));
            return;
        }
    };
    let statuses: Vec<db::TwitchLiveStatus> = statuses
        .into_iter()
        .map(|status| db::TwitchLiveStatus {
            channel_id: status.channel_id,
            live: status.live,
            title: status.title,
            viewers: status.viewers,
            started_ms: status.started_ms,
            name: status.name,
            avatar_url: status.avatar_url,
            game: status.game,
            vod_id: status.vod_id,
        })
        .collect();
    match db::twitch_apply_round(&mut tx, &statuses, &fallback_logins, now_ms).await {
        Ok(_) => {
            if let Err(error) = tx.commit().await {
                logging::warn(&format!("twitch live poll: commit failed: {error}"));
            } else {
                // Wakes /x/live long-polls to re-read their live set.
                api::notify_live_changed();
            }
        }
        Err(error) => logging::warn(&format!(
            "twitch live poll: applying statuses failed: {error}"
        )),
    }
}

/// Spawns the detached poller loop. The loop never returns and never
/// panics; the `JoinHandle` may be dropped. `interval` is the round period,
/// normally [`TWITCH_LIVE_TICK_SECS`] seconds.
pub fn spawn_twitch_live_loop(
    db: Db,
    twitch: api::TwitchSource,
    interval: Duration,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(interval);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut ticks = 0_u64;
        loop {
            interval.tick().await;
            poll_once(&db, &twitch).await;
            Box::pin(resolve_vods_once(&db, &twitch)).await;
            if ticks.is_multiple_of(META_EVERY_TICKS) {
                Box::pin(refresh_meta_once(&db, &twitch)).await;
            }
            ticks += 1;
        }
    })
}
