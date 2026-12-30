//! The stored read path of the authenticated feed: a channel's items are
//! served from the feed store when the channel was refreshed within
//! `STORE_MAX_AGE_SECS`; every channel not served from the store (and the
//! whole feed on a database error) goes through the live path unchanged.

use std::collections::HashMap;
use std::collections::HashSet;

use db::StoredFeedItem;
use db::recently_refreshed_channel_ids;
use model::streams::StreamItem;

/// A channel's stored feed is trusted only if the channel was refreshed
/// within 24 hours.
pub const STORE_MAX_AGE_SECS: i64 = 86_400;

/// The channel ids per store read; the db functions accept at most 500.
const MAX_IDS_PER_QUERY: usize = 500;

/// The stored items of one served channel, in stored order (newest first).
pub struct StoredChannel {
    /// The channel the items belong to.
    pub channel_id: String,
    /// The channel's items, newest first.
    pub items: Vec<StreamItem>,
}

/// The stored items of the channels the store served, plus the channels
/// left to the live path, in request order.
pub struct StoredFeed {
    /// The served channels and their items, in stored order.
    pub groups: Vec<StoredChannel>,
    /// The requested channels not served from the store, in request order.
    pub unserved: Vec<String>,
}

/// The stored rows grouped per channel: each payload is read back as a
/// stream item and an item whose payload does not read back is skipped;
/// the groups and their items keep the stored order, and a channel whose
/// items all fail to read back (or has none) is not served.
pub fn group_stored_items(rows: Vec<StoredFeedItem>, channel_ids: &[String]) -> StoredFeed {
    let mut groups: Vec<StoredChannel> = Vec::new();
    // The rows interleave channels (they are sorted by upload time), so a
    // channel's group is found by index, not by scanning every group.
    let mut group_index: HashMap<String, usize> = HashMap::new();
    for row in rows {
        let Ok(item) = serde_json::from_value::<StreamItem>(row.payload) else {
            continue;
        };
        if let Some(group) = group_index
            .get(&row.channel_id)
            .and_then(|&index| groups.get_mut(index))
        {
            group.items.push(item);
        } else {
            group_index.insert(row.channel_id.clone(), groups.len());
            groups.push(StoredChannel {
                channel_id: row.channel_id,
                items: vec![item],
            });
        }
    }
    let served: HashSet<&str> = groups
        .iter()
        .map(|group| group.channel_id.as_str())
        .collect();
    let unserved: Vec<String> = channel_ids
        .iter()
        .filter(|channel_id| !served.contains(channel_id.as_str()))
        .cloned()
        .collect();
    StoredFeed { groups, unserved }
}

/// The stored items of the channels in `channel_ids` that were refreshed
/// within `STORE_MAX_AGE_SECS`: the newest `limit` stored rows of each
/// read of up to 500 channels (one limit for all of them, not one per
/// channel), or `None` when any database query fails so the caller takes
/// the complete live path. A fresh channel whose rows all fall past the
/// limit counts as served with no items: none of them would make the cut.
pub async fn stored_channel_items(
    db: &db::Db,
    channel_ids: &[String],
    limit: i64,
) -> Option<StoredFeed> {
    let mut recent: Vec<String> = Vec::new();
    for chunk in channel_ids.chunks(MAX_IDS_PER_QUERY) {
        let chunk: Vec<String> = chunk.to_vec();
        recent.extend(
            recently_refreshed_channel_ids(db.pool(), &chunk, STORE_MAX_AGE_SECS)
                .await
                .ok()?,
        );
    }
    let recent: HashSet<String> = recent.into_iter().collect();
    let recent: Vec<String> = channel_ids
        .iter()
        .filter(|channel_id| recent.contains(channel_id.as_str()))
        .cloned()
        .collect();
    let mut rows: Vec<StoredFeedItem> = Vec::new();
    let mut cut_off: HashSet<String> = HashSet::new();
    for chunk in recent.chunks(MAX_IDS_PER_QUERY) {
        let chunk_rows = db.newest_feed_items(chunk, limit).await.ok()?;
        cut_off.extend(cut_off_channels(chunk, &chunk_rows, limit));
        rows.extend(chunk_rows);
    }
    let mut feed = group_stored_items(rows, channel_ids);
    feed.unserved
        .retain(|channel_id| !cut_off.contains(channel_id.as_str()));
    Some(feed)
}

/// The channels of `chunk` with no row in `rows` when `rows` was cut at
/// `limit`: their stored items are all older than the cut, so they need no
/// live fetch. When `rows` is shorter than the limit, a missing channel
/// has no stored rows at all and is not returned.
pub fn cut_off_channels(chunk: &[String], rows: &[StoredFeedItem], limit: i64) -> Vec<String> {
    if i64::try_from(rows.len()).unwrap_or(i64::MAX) < limit {
        return Vec::new();
    }
    let present: HashSet<&str> = rows.iter().map(|row| row.channel_id.as_str()).collect();
    chunk
        .iter()
        .filter(|channel_id| !present.contains(channel_id.as_str()))
        .cloned()
        .collect()
}

#[cfg(test)]
#[path = "feed_stored_tests.rs"]
mod tests;
