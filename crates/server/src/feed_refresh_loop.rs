//! The background feed refresher: a periodic loop that keeps the stored feed
//! items of subscribed channels fresh and prunes stale state. It runs only
//! when a database is configured.

use std::sync::Arc;
use std::time::Duration;

use db::Db;
use db::DueChannel;
use extractor::Extractor;

use crate::feed_refresh::refresh_channel;

/// The period between two refresh cycles.
pub const TICK_SECS: u64 = 60;
/// Every how many ticks the maintenance pass runs (about every 10 minutes).
pub const MAINTENANCE_EVERY_TICKS: u64 = 10;
/// The maximum number of channels one refresh cycle may claim.
pub const CLAIM_LIMIT: i64 = 50;
/// The maximum number of channels refreshed at the same time.
pub const CONCURRENCY: usize = 4;
/// The maximum time one channel's refresh may take.
pub const CHANNEL_TIMEOUT_SECS: u64 = 60;
/// The maximum age of a stored feed item before maintenance removes it
/// (30 days).
pub const RETENTION_MAX_AGE_SECS: i64 = 2_592_000;

/// The maintenance pass: create feed-state rows for newly subscribed
/// channels, remove the rows of channels no one subscribes to anymore, and
/// delete stored feed items older than the retention period. A failed step
/// never stops the remaining steps.
pub async fn maintain_once(db: &Db) {
    let subscribed = db.list_subscribed_channel_ids(5000).await;
    if let Ok(ids) = subscribed
        && !ids.is_empty()
    {
        let _ = db.ensure_channel_feed_state(&ids).await;
    }
    let _ = db.delete_unsubscribed_feed_state().await;
    let _ = db
        .delete_feed_items_older_than(RETENTION_MAX_AGE_SECS)
        .await;
}

/// One refresh cycle: claim up to [`CLAIM_LIMIT`] due channels and refresh
/// them with at most [`CONCURRENCY`] running at once. A failed or timed-out
/// refresh still finishes its channel with no new video, backing the
/// interval off (the claim lease already prevents an immediate retry).
/// Returns the number of channels claimed.
pub async fn refresh_once<E>(
    db: &Db,
    extractor: &E,
    client: &reqwest::Client,
    rss_base: &str,
) -> usize
where
    E: Extractor + Send + Sync,
{
    let claimed = match db.claim_due_channels(CLAIM_LIMIT).await {
        Ok(claimed) => claimed,
        Err(_) => return 0,
    };
    let claimed_count = claimed.len();
    let mut pending = claimed.into_iter();
    while let Some(first) = pending.next() {
        match (pending.next(), pending.next(), pending.next()) {
            (None, None, None) => {
                refresh_due_channel(db, extractor, client, rss_base, first).await;
            }
            (Some(second), None, None) => {
                tokio::join!(
                    refresh_due_channel(db, extractor, client, rss_base, first),
                    refresh_due_channel(db, extractor, client, rss_base, second),
                );
            }
            (Some(second), Some(third), None) => {
                tokio::join!(
                    refresh_due_channel(db, extractor, client, rss_base, first),
                    refresh_due_channel(db, extractor, client, rss_base, second),
                    refresh_due_channel(db, extractor, client, rss_base, third),
                );
            }
            (Some(second), Some(third), Some(fourth)) => {
                tokio::join!(
                    refresh_due_channel(db, extractor, client, rss_base, first),
                    refresh_due_channel(db, extractor, client, rss_base, second),
                    refresh_due_channel(db, extractor, client, rss_base, third),
                    refresh_due_channel(db, extractor, client, rss_base, fourth),
                );
            }
            // An iterator never yields `None` before `Some`, so these mixed
            // cases cannot occur.
            _ => {}
        }
    }
    claimed_count
}

/// Refreshes one claimed channel within the per-channel timeout and finishes
/// its refresh, regardless of the outcome.
async fn refresh_due_channel<E>(
    db: &Db,
    extractor: &E,
    client: &reqwest::Client,
    rss_base: &str,
    channel: DueChannel,
) where
    E: Extractor + Send + Sync,
{
    let found_new = match tokio::time::timeout(
        Duration::from_secs(CHANNEL_TIMEOUT_SECS),
        refresh_channel(db, extractor, client, rss_base, &channel.channel_id),
    )
    .await
    {
        Ok(Ok(found_new)) => found_new,
        _ => false,
    };
    let _ = db
        .finish_channel_refresh(&channel.channel_id, found_new)
        .await;
}

/// Spawns the detached background refresher: the first tick runs the
/// maintenance pass before the refresh cycle, then the maintenance pass runs
/// on every [`MAINTENANCE_EVERY_TICKS`]-th tick and one refresh cycle runs on
/// every tick. The loop never returns and never panics; the `JoinHandle` may
/// be dropped, so the task is detached.
pub fn spawn_feed_refresh<E>(
    db: Db,
    extractor: Arc<E>,
    client: reqwest::Client,
    rss_base: String,
) -> tokio::task::JoinHandle<()>
where
    E: Extractor + Send + Sync + 'static,
{
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(TICK_SECS));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut ticks = 0_u64;
        loop {
            interval.tick().await;
            ticks += 1;
            if ticks % MAINTENANCE_EVERY_TICKS == 1 {
                maintain_once(&db).await;
            }
            refresh_once(&db, &*extractor, &client, &rss_base).await;
        }
    })
}
