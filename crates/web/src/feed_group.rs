//! The grouped feed view: the feed items grouped by their channel, the
//! groups ordered by the newest known upload of each channel.

use std::collections::HashMap;

use maud::Markup;
use model::StreamItem;

use crate::card::item_card;
use crate::feed::{feed_card, order_feed};

/// One feed group: the heading data of a channel and its cards.
pub struct FeedGroup {
    pub channel_name: String,
    pub channel_url: String,
    pub cards: Vec<Markup>,
    /// The sort key of the group: groups without a known upload date last,
    /// then the newest known upload first.
    order: (bool, std::cmp::Reverse<i64>),
}

/// The feed items grouped by channel: the groups follow the newest known
/// upload of each channel, each group keeps the live-first ordering, and the
/// items without a resolvable channel are dropped.
pub fn group_by_channel(items: &[StreamItem]) -> Vec<FeedGroup> {
    struct Acc {
        name: String,
        newest: Option<i64>,
        items: Vec<StreamItem>,
    }
    let mut order: Vec<String> = Vec::new();
    let mut map: HashMap<String, Acc> = HashMap::new();
    for item in items {
        // A YouTube channel groups by its id, a Twitch one (twitch-feed-1)
        // by its page; the key is also the heading's link.
        let Some(id) = item.uploader_url.as_deref().and_then(|url| {
            url.strip_prefix("/channel/")
                .map(|id| format!("/ui/channel/{id}"))
                .or_else(|| url.starts_with("/ui/tw/").then(|| url.to_owned()))
        }) else {
            continue;
        };
        if !map.contains_key(&id) {
            order.push(id.clone());
        }
        let name = item.uploader_name.clone().unwrap_or_default();
        let acc = map.entry(id).or_insert_with(|| Acc {
            name,
            newest: None,
            items: Vec::new(),
        });
        if item.uploaded >= 0 {
            let best = acc
                .newest
                .map(|seen| seen.max(item.uploaded))
                .unwrap_or(item.uploaded);
            acc.newest = Some(best);
        }
        acc.items.push(item.clone());
    }
    let mut groups: Vec<FeedGroup> = Vec::new();
    for id in order {
        let Some(acc) = map.remove(&id) else {
            continue;
        };
        let cards: Vec<Markup> = order_feed(acc.items)
            .iter()
            .map(|item| item_card(&feed_card(item)))
            .collect();
        let newest = acc.newest.unwrap_or(i64::MIN);
        groups.push(FeedGroup {
            channel_name: acc.name,
            channel_url: id,
            cards,
            order: (newest < 0, std::cmp::Reverse(newest)),
        });
    }
    groups.sort_by_key(|group| group.order);
    groups
}
