//! Unit tests for the feed's merge/sort and channel-id parsing.

use model::streams::StreamItem;

use crate::feed::{merge_and_sort, parse_channel_ids};

const CHANNEL_A: &str = "UC01234567890123456789AB";
const CHANNEL_B: &str = "UC5432109876543210AB12CD";

fn item(title: &str, uploaded: i64) -> StreamItem {
    StreamItem {
        title: Some(title.to_owned()),
        uploaded,
        ..Default::default()
    }
}

fn titles(items: &[StreamItem]) -> Vec<&str> {
    items
        .iter()
        .map(|item| item.title.as_deref().unwrap_or_default())
        .collect()
}

#[test]
fn merge_and_sort_orders_newest_first_and_keeps_order_on_ties() {
    let pages = vec![
        vec![item("a", 2), item("b", 2)],
        vec![item("c", 1), item("d", 3)],
    ];
    let merged = merge_and_sort(pages, 10);
    assert_eq!(titles(&merged), vec!["d", "a", "b", "c"]);
}

#[test]
fn merge_and_sort_truncates_to_cap() {
    let pages = vec![vec![item("a", 1), item("b", 2), item("c", 3)]];
    let merged = merge_and_sort(pages, 2);
    assert_eq!(titles(&merged), vec!["c", "b"]);
}

#[test]
fn parse_channel_ids_trims_skips_invalid_and_dedupes() {
    let ids = parse_channel_ids(&format!(" {CHANNEL_A} , {CHANNEL_B} ,bad, {CHANNEL_A} "));
    assert_eq!(ids, vec![CHANNEL_A, CHANNEL_B]);
}
