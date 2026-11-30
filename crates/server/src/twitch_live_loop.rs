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
        })
        .collect();
    match db::twitch_apply_round(&mut tx, &statuses, &fallback_logins, now_ms).await {
        Ok(_) => {
            if let Err(error) = tx.commit().await {
                logging::warn(&format!("twitch live poll: commit failed: {error}"));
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
        loop {
            interval.tick().await;
            poll_once(&db, &twitch).await;
        }
    })
}
