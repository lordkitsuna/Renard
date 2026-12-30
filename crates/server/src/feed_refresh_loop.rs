//! The background feed refresher: a periodic loop that keeps the stored feed
//! items of subscribed channels fresh and prunes stale state. It runs only
//! when a database is configured.

use std::sync::Arc;
use std::time::Duration;

use db::Db;
use db::DueChannel;
use extractor::Extractor;

use crate::feed_refresh::RefreshError;
use crate::feed_refresh::refresh_channel;

/// The period between two refresh cycles.
pub const TICK_SECS: u64 = 60;
/// Every how many ticks the maintenance pass runs (about every 10 minutes).
pub const MAINTENANCE_EVERY_TICKS: u64 = 10;
/// The maximum number of channels one refresh cycle may claim.
pub const CLAIM_LIMIT: i64 = 50;
/// YouTube channels whose display data is refreshed per maintenance round
/// (every [`MAINTENANCE_EVERY_TICKS`] ticks, lib-3): about 60 an hour.
pub const META_BACKFILL_LIMIT: i64 = 10;
/// The YouTube live check runs every this many ticks (lib-6): 3 minutes.
pub const LIVE_EVERY_TICKS: u64 = 3;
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
    match db.list_subscribed_channel_ids(5000).await {
        Ok(ids) if !ids.is_empty() => {
            if let Err(err) = db.ensure_channel_feed_state(&ids).await {
                crate::logging::warn(&format!(
                    "feed maintenance: feed-state setup failed: {err:?}"
                ));
            }
        }
        Ok(_) => {}
        Err(err) => crate::logging::warn(&format!(
            "feed maintenance: subscription lookup failed: {err:?}"
        )),
    }
    if let Err(err) = db.delete_unsubscribed_feed_state().await {
        crate::logging::warn(&format!("feed maintenance: pruning failed: {err:?}"));
    }
    if let Err(err) = db
        .delete_feed_items_older_than(RETENTION_MAX_AGE_SECS)
        .await
    {
        crate::logging::warn(&format!(
            "feed maintenance: retention delete failed: {err:?}"
        ));
    }
}

/// One refresh cycle: claim up to [`CLAIM_LIMIT`] due channels and refresh
/// them with at most [`CONCURRENCY`] running at once. A failed or timed-out
/// refresh still finishes its channel with no new video, backing the
/// interval off (the claim lease already prevents an immediate retry); a
/// gone channel is recorded in its gone state instead.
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
        Err(err) => {
            crate::logging::warn(&format!("feed refresh: claiming channels failed: {err:?}"));
            return 0;
        }
    };
    let claimed_count = claimed.len();
    // Refresh in uniform batches of [`CONCURRENCY`] with a single 4-way
    // `join!`. The old code had a `match` on how many channels were left, so
    // it instantiated separate 1/2/3/4-way `join!`s; each one became its own
    // large state-machine local (every arm embeds a full channel refresh: an
    // HTTP fetch + RSS parse, ~115 KiB per future in a debug build). Their
    // sum overflowed the worker thread's 2 MiB stack on the first tick. One
    // uniform join keeps a single state machine; a batch with fewer than four
    // channels pads the missing slots with empty placeholders.
    for chunk in claimed.chunks(CONCURRENCY) {
        let mut slots = [None, None, None, None];
        for (slot, channel) in slots.iter_mut().zip(chunk) {
            *slot = Some(channel.clone());
        }
        let [first, second, third, fourth] = slots;
        tokio::join!(
            refresh_slot(db, extractor, client, rss_base, first),
            refresh_slot(db, extractor, client, rss_base, second),
            refresh_slot(db, extractor, client, rss_base, third),
            refresh_slot(db, extractor, client, rss_base, fourth),
        );
    }
    claimed_count
}

/// Refreshes the claimed channel held by a slot. A missing slot is an empty
/// placeholder so every batch shares the same uniform join.
async fn refresh_slot<E>(
    db: &Db,
    extractor: &E,
    client: &reqwest::Client,
    rss_base: &str,
    channel: Option<DueChannel>,
) where
    E: Extractor + Send + Sync,
{
    if let Some(channel) = channel {
        refresh_due_channel(db, extractor, client, rss_base, channel).await;
    }
}

/// Refreshes one claimed channel within the per-channel timeout and records
/// the outcome: a channel reported as gone is tracked in its gone state
/// (backing the interval off to 24 h once it has been gone three times in a
/// row), every other outcome finishes the refresh with no new video.
async fn refresh_due_channel<E>(
    db: &Db,
    extractor: &E,
    client: &reqwest::Client,
    rss_base: &str,
    channel: DueChannel,
) where
    E: Extractor + Send + Sync,
{
    let result = tokio::time::timeout(
        Duration::from_secs(CHANNEL_TIMEOUT_SECS),
        refresh_channel(db, extractor, client, rss_base, &channel.channel_id),
    )
    .await
    .ok();
    let found_new = match result {
        Some(Err(RefreshError::NotFound)) => {
            if let Err(err) = db.record_gone_channel(&channel.channel_id).await {
                crate::logging::warn(&format!(
                    "feed refresh of {}: recording the gone channel failed: {err:?}",
                    channel.channel_id
                ));
            }
            return;
        }
        Some(Ok(found_new)) => found_new,
        Some(Err(err)) => {
            crate::logging::warn(&format!(
                "feed refresh of {} failed: {err:?}",
                channel.channel_id
            ));
            false
        }
        None => {
            crate::logging::warn(&format!(
                "feed refresh of {} timed out after {CHANNEL_TIMEOUT_SECS}s",
                channel.channel_id
            ));
            false
        }
    };
    if let Err(err) = db
        .finish_channel_refresh(&channel.channel_id, found_new)
        .await
    {
        crate::logging::warn(&format!(
            "feed refresh of {}: finishing the refresh failed: {err:?}",
            channel.channel_id
        ));
    }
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
            if ticks.is_multiple_of(LIVE_EVERY_TICKS) {
                Box::pin(crate::feed_refresh::youtube_live_round(&db, &*extractor)).await;
            }
            if ticks % MAINTENANCE_EVERY_TICKS == 1 {
                maintain_once(&db).await;
                Box::pin(crate::feed_refresh::backfill_channel_meta(
                    &db,
                    &*extractor,
                    META_BACKFILL_LIMIT,
                ))
                .await;
            }
            refresh_once(&db, &*extractor, &client, &rss_base).await;
        }
    })
}
