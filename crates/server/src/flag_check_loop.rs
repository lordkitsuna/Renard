//! The optional background playability check (lib-2, `[feed]
//! check_new_items`): fetches the streams of newly discovered YouTube
//! videos at a fixed rate. The fetch goes through the cached extractor, so
//! its playability recorder stores the answer and the cache is warmed.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use api::VideoId;
use db::Db;
use extractor::Extractor;

/// Seconds between check rounds at 60 checks an hour or more.
pub const CHECK_TICK_SECS: u64 = 60;
/// Only videos discovered this recently are checked.
const MAX_AGE_HOURS: i32 = 48;
/// A video whose check taught nothing (bot wall, network) waits this long
/// before it is tried again.
const RETRY_AFTER: Duration = Duration::from_secs(24 * 60 * 60);

/// The checks one round may make for an hourly rate: at least one.
#[must_use]
pub fn per_round(rate_per_hour: u32) -> usize {
    let rounds_per_hour = (3600 / CHECK_TICK_SECS) as u32;
    rate_per_hour.div_ceil(rounds_per_hour).max(1) as usize
}

/// Seconds between rounds for an hourly rate. fix-check-rate: below 60
/// an hour a round of one check every minute made 60 an hour whatever the
/// setting; the rounds are spread out instead (never more than the rate).
#[must_use]
pub fn round_secs(rate_per_hour: u32) -> u64 {
    let rounds_per_hour = 3600 / CHECK_TICK_SECS;
    if u64::from(rate_per_hour) >= rounds_per_hour {
        CHECK_TICK_SECS
    } else {
        3600_u64.div_ceil(u64::from(rate_per_hour.max(1)))
    }
}

/// Runs one round: fetches the streams of up to `budget` unchecked recent
/// videos not tried within [`RETRY_AFTER`], and returns their ids.
pub async fn check_once<E: Extractor>(
    db: &Db,
    extractor: &E,
    budget: usize,
    attempted: &mut HashMap<String, Instant>,
) -> Vec<String> {
    attempted.retain(|_, at| at.elapsed() < RETRY_AFTER);
    let limit = i64::try_from(budget + attempted.len()).unwrap_or(i64::MAX);
    let queue = match db.unchecked_recent_videos(MAX_AGE_HOURS, limit).await {
        Ok(queue) => queue,
        Err(err) => {
            crate::logging::warn(&format!("feed flag check: queue lookup failed: {err:?}"));
            return Vec::new();
        }
    };
    let mut checked = Vec::new();
    for id in queue {
        if checked.len() >= budget {
            break;
        }
        if attempted.contains_key(&id) {
            continue;
        }
        attempted.insert(id.clone(), Instant::now());
        let Ok(video_id) = VideoId::try_new(&id) else {
            continue;
        };
        let _answer = extractor.streams(&video_id).await;
        checked.push(id);
    }
    checked
}

/// Starts the check loop at `rate_per_hour`.
pub fn spawn_flag_check<E>(
    db: Db,
    extractor: Arc<E>,
    rate_per_hour: u32,
) -> tokio::task::JoinHandle<()>
where
    E: Extractor + Send + Sync + 'static,
{
    tokio::spawn(async move {
        let budget = per_round(rate_per_hour);
        let mut attempted = HashMap::new();
        let mut interval = tokio::time::interval(Duration::from_secs(round_secs(rate_per_hour)));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            interval.tick().await;
            check_once(&db, &*extractor, budget, &mut attempted).await;
        }
    })
}

#[cfg(test)]
#[path = "flag_check_loop_tests.rs"]
mod tests;
