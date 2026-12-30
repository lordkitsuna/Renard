//! Unit tests for the stored read path: grouping stored rows per channel
//! and reporting the channels the store does not serve.

use db::StoredFeedItem;
use model::streams::StreamItem;

use crate::feed_stored::cut_off_channels;
use crate::feed_stored::group_stored_items;

const CHANNEL_A: &str = "UC01234567890123456789AB";
const CHANNEL_B: &str = "UC5432109876543210AB12CD";

fn item(title: &str, uploaded: i64) -> StreamItem {
    StreamItem {
        title: Some(title.to_owned()),
        uploaded,
        ..Default::default()
    }
}

fn row(
    channel_id: &str,
    video_id: &str,
    uploaded_ms: i64,
    payload: serde_json::Value,
) -> StoredFeedItem {
    StoredFeedItem {
        channel_id: channel_id.to_owned(),
        video_id: video_id.to_owned(),
        uploaded_ms,
        payload,
    }
}

fn payload(title: &str, uploaded: i64) -> serde_json::Value {
    serde_json::to_value(item(title, uploaded)).expect("a stream item serializes")
}

#[test]
fn stored_groups_preserve_order_and_channel() {
    let rows = vec![
        row(CHANNEL_A, "v1", 300, payload("a-2", 300)),
        row(CHANNEL_B, "v2", 200, payload("b-1", 200)),
        row(CHANNEL_A, "v3", 100, payload("a-1", 100)),
    ];
    let ids = vec![CHANNEL_A.to_owned(), CHANNEL_B.to_owned()];
    let feed = group_stored_items(rows, &ids);
    assert_eq!(feed.groups.len(), 2, "both channels are served");
    assert_eq!(feed.groups[0].channel_id, CHANNEL_A);
    assert_eq!(
        feed.groups[0]
            .items
            .iter()
            .map(|item| item.title.as_deref())
            .collect::<Vec<_>>(),
        [Some("a-2"), Some("a-1")],
        "the channel's items keep the stored order"
    );
    assert_eq!(feed.groups[1].channel_id, CHANNEL_B);
    assert_eq!(feed.groups[1].items.len(), 1);
    assert!(
        feed.unserved.is_empty(),
        "no channel is left to the live path"
    );
}

#[test]
fn stored_group_skips_undeserializable_payloads() {
    let rows = vec![
        row(CHANNEL_A, "v1", 300, payload("a-2", 300)),
        row(CHANNEL_A, "v2", 200, serde_json::json!(42)),
        row(CHANNEL_A, "v3", 100, payload("a-1", 100)),
    ];
    let ids = vec![CHANNEL_A.to_owned()];
    let feed = group_stored_items(rows, &ids);
    assert_eq!(feed.groups.len(), 1, "the channel is served");
    assert_eq!(
        feed.groups[0]
            .items
            .iter()
            .map(|item| item.title.as_deref())
            .collect::<Vec<_>>(),
        [Some("a-2"), Some("a-1")],
        "the bad payload is skipped, the rest keeps the stored order"
    );
    assert!(feed.unserved.is_empty());
}

#[test]
fn stored_channel_with_only_bad_payloads_is_not_served() {
    let rows = vec![
        row(CHANNEL_A, "v1", 300, serde_json::json!("not an item")),
        row(CHANNEL_A, "v2", 200, serde_json::json!(42)),
    ];
    let ids = vec![CHANNEL_A.to_owned(), CHANNEL_B.to_owned()];
    let feed = group_stored_items(rows, &ids);
    assert!(feed.groups.is_empty(), "no readable item yields no group");
    assert_eq!(
        feed.unserved, ids,
        "every channel without a readable item goes to the live path"
    );
}

#[test]
fn stored_empty_input_serves_nothing() {
    let ids = vec![CHANNEL_A.to_owned(), CHANNEL_B.to_owned()];
    let feed = group_stored_items(Vec::new(), &ids);
    assert!(feed.groups.is_empty());
    assert_eq!(feed.unserved, ids, "every channel goes to the live path");

    let feed = group_stored_items(Vec::new(), &[]);
    assert!(feed.groups.is_empty());
    assert!(feed.unserved.is_empty());
}

#[test]
fn channels_missing_from_a_full_read_are_cut_off() {
    let rows = vec![
        row(CHANNEL_A, "v1", 300, payload("a-2", 300)),
        row(CHANNEL_A, "v2", 200, payload("a-1", 200)),
    ];
    let chunk = vec![CHANNEL_A.to_owned(), CHANNEL_B.to_owned()];
    assert_eq!(
        cut_off_channels(&chunk, &rows, 2),
        vec![CHANNEL_B.to_owned()],
        "a read that hit its limit cut the missing channel off"
    );
    assert!(
        cut_off_channels(&chunk, &rows, 3).is_empty(),
        "a read under its limit means the missing channel has no rows"
    );
}
