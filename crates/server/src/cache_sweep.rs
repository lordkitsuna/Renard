//! Periodic cleanup of the Postgres metadata cache and expired login
//! sessions: cache rows older than the 7-day fallback age and expired
//! sessions are deleted at startup and every 6 hours. Runs only when a
//! database is configured; a database failure (or a panic) in the sweep
//! must never affect request handling or startup, so failures are logged as
//! warnings and the sweep carries on.

use std::time::Duration;

use extractor::PERSISTENT_MAX_AGE_SECS;

/// How often the sweep runs after the initial run.
pub(crate) const SWEEP_PERIOD: Duration = Duration::from_secs(6 * 60 * 60);

/// Age in seconds passed to each sweep; mirrors the extractor's 7-day
/// fallback age so the sweep and the cache stay in lockstep.
pub(crate) const SWEEP_MAX_AGE_SECS: i64 = PERSISTENT_MAX_AGE_SECS;

/// Deletes metadata cache rows older than `max_age_secs` and all expired
/// sessions; returns the number of cache rows deleted. Returns 0 on any
/// database error, which is logged as a warning.
pub async fn sweep_once(db: &db::Db, max_age_secs: i64) -> u64 {
    if let Err(err) = db.delete_expired_sessions().await {
        crate::logging::warn(&format!("cache sweep: session cleanup failed: {err:?}"));
    }
    match db.delete_cached_metadata_older_than(max_age_secs).await {
        Ok(deleted) => deleted,
        Err(err) => {
            crate::logging::warn(&format!("cache sweep: metadata delete failed: {err:?}"));
            0
        }
    }
}

/// Spawns the detached cleanup loop: one sweep immediately, then one
/// every [`SWEEP_PERIOD`]. The loop never returns and never panics; the
/// `JoinHandle` is dropped, so the task is detached.
pub fn spawn_cache_sweep(db: db::Db) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(SWEEP_PERIOD);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        // The first tick completes at once: that is the startup sweep (with
        // the sweep before the tick, startup swept twice in a row).
        loop {
            interval.tick().await;
            sweep_once(&db, SWEEP_MAX_AGE_SECS).await;
        }
    });
}
