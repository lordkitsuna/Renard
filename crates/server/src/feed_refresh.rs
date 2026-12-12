//! Refreshing one subscribed channel's stored feed items: the Atom RSS feed
//! is only a cheap change detector, the full feed items always come from the
//! extractor and are stored as JSON rows for the read path.

use std::collections::HashSet;

use api::StreamItem;
use api::channel_meta_of;
use api::items_from_channel;
use db::Db;
use db::FeedItemRow;
use extractor::ExtractError;
use extractor::Extractor;
use serde_json::Value;

use crate::feed_rss::RssError;
use crate::feed_rss::fetch_channel_feed;

/// The error classes a channel refresh can fail with; the variants carry no
/// payloads so nothing from upstream or the database leaks.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum RefreshError {
    /// The channel or its feed was reported as gone (deleted or terminated).
    NotFound,
    /// The extractor could not fetch the channel's videos.
    Extractor,
    /// The database could not be read from or written to.
    Db,
}

/// How many stored feed items a channel may keep at most, newest first;
/// mirrors the database's upsert cap.
const MAX_STORED_FEED_ITEMS: usize = 200;

/// Refreshes the stored feed items of one channel and reports whether the
/// extractor surfaced a video the channel had not stored yet.
///
/// The RSS feed is fetched first and used only to detect new video ids: when
/// every RSS id is already stored (an empty feed counts as "nothing new") the
/// refresh ends without calling the extractor or writing anything. Otherwise
/// the extractor's first channel page is fetched exactly once and its videos
/// are stored as feed rows. An empty extractor result stores nothing and
/// reports no new video.
pub async fn refresh_channel<E>(
    db: &Db,
    extractor: &E,
    client: &reqwest::Client,
    rss_base: &str,
    channel_id: &str,
) -> Result<bool, RefreshError>
where
    E: Extractor + Send + Sync,
{
    let stored = db
        .list_feed_video_ids(channel_id)
        .await
        .map_err(|_| RefreshError::Db)?;
    let stored_ids: HashSet<&str> = stored.iter().map(String::as_str).collect();

    let rss_has_new_id = match fetch_channel_feed(client, rss_base, channel_id).await {
        Ok(entries) => entries
            .iter()
            .any(|entry| !stored_ids.contains(entry.video_id.as_str())),
        Err(RssError::Http(404)) => return Err(RefreshError::NotFound),
        Err(_) => true,
    };
    if !rss_has_new_id {
        return Ok(false);
    }

    let channel = match extractor.channel(channel_id).await {
        Ok(channel) => channel,
        Err(ExtractError::NotFound) => return Err(RefreshError::NotFound),
        Err(_) => return Err(RefreshError::Extractor),
    };
    // lib-3: the channel answer also carries its display data.
    db.upsert_channel_meta(&channel_meta_of(channel_id, &channel))
        .await
        .map_err(|_| RefreshError::Db)?;
    let found_new =
        store_extractor_items(db, channel_id, &items_from_channel(channel), &stored_ids).await?;
    Ok(found_new)
}

/// YouTube channels whose display data is older than this are fetched again
/// by [`backfill_channel_meta`] (lib-3).
pub const META_MAX_AGE_HOURS: i32 = 7 * 24;

/// Fetches up to `limit` subscribed YouTube channels whose display data is
/// missing or stale and stores it, with their current uploads as feed rows
/// (the answer carries them anyway). Channels that rarely upload are never
/// fetched by the RSS-driven refresh, so this keeps their names, avatars,
/// banners and descriptions current. Returns how many were stored; a
/// failing channel is skipped until its turn comes again.
pub async fn backfill_channel_meta<E>(db: &Db, extractor: &E, limit: i64) -> usize
where
    E: Extractor + Send + Sync,
{
    let Ok(stale) = db
        .stale_channel_meta("youtube", META_MAX_AGE_HOURS, limit)
        .await
    else {
        return 0;
    };
    let mut stored = 0;
    for (channel_id, _handle) in stale {
        let Ok(channel) = extractor.channel(&channel_id).await else {
            continue;
        };
        if db
            .upsert_channel_meta(&channel_meta_of(&channel_id, &channel))
            .await
            .is_err()
        {
            continue;
        }
        stored += 1;
        let Ok(known) = db.list_feed_video_ids(&channel_id).await else {
            continue;
        };
        let known_ids: HashSet<&str> = known.iter().map(String::as_str).collect();
        let _new =
            store_extractor_items(db, &channel_id, &items_from_channel(channel), &known_ids).await;
    }
    stored
}

/// Converts the extractor's channel items into feed rows, stores them, and
/// reports whether any of the extractor's video ids was not yet stored.
async fn store_extractor_items(
    db: &Db,
    channel_id: &str,
    items: &[StreamItem],
    stored_ids: &HashSet<&str>,
) -> Result<bool, RefreshError> {
    let mut rows = Vec::new();
    let mut found_new = false;
    for item in items {
        let Some(row) = to_feed_row(item) else {
            continue;
        };
        if !stored_ids.contains(row.video_id.as_str()) {
            found_new = true;
        }
        rows.push(row);
    }
    rows.sort_by(|a, b| {
        b.uploaded_ms
            .cmp(&a.uploaded_ms)
            .then_with(|| a.video_id.cmp(&b.video_id))
    });
    rows.truncate(MAX_STORED_FEED_ITEMS);
    db.upsert_feed_items(channel_id, &rows)
        .await
        .map_err(|_| RefreshError::Db)?;
    // lib-2: the listing's members-only badges, for /x/feed's membersOnly.
    let members_only: Vec<String> = items
        .iter()
        .filter(|item| item.access == api::ItemAccess::MembersOnly)
        .filter_map(|item| video_id_from_url(item.url.as_deref()?))
        .collect();
    db.mark_members_only_if_unknown("youtube", &members_only)
        .await
        .map_err(|_| RefreshError::Db)?;
    Ok(found_new)
}

/// The feed row for one extractor item: the video id parsed from the item's
/// watch URL and the item serialized exactly as the feed route renders it.
/// `None` when the item has no valid video id or does not serialize.
pub(crate) fn to_feed_row(item: &StreamItem) -> Option<FeedItemRow> {
    let video_id = video_id_from_url(item.url.as_deref()?)?;
    let uploaded_ms = if item.uploaded > 0 { item.uploaded } else { 0 };
    let payload: Value = serde_json::to_value(item).ok()?;
    Some(FeedItemRow {
        video_id,
        uploaded_ms,
        payload,
    })
}

/// The video id of a `/watch?v=...` URL, or `None` when the URL is not a
/// watch URL or the id is not a valid YouTube video id.
pub(crate) fn video_id_from_url(url: &str) -> Option<String> {
    let id = url.strip_prefix("/watch?v=")?;
    if id.len() != 11 || !id.bytes().all(is_video_id_char) {
        return None;
    }
    Some(id.to_owned())
}

fn is_video_id_char(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_'
}
