//! Unit tests of the "autoplay next" target.

use super::*;

#[test]
fn the_next_id_follows_the_current_one() {
    let ids: Vec<String> = ["aaaaaaaaaaa", "bbbbbbbbbbb", "ccccccccccc"]
        .iter()
        .map(|id| (*id).to_owned())
        .collect();
    assert_eq!(after(&ids, "aaaaaaaaaaa"), Some("bbbbbbbbbbb"));
    assert_eq!(after(&ids, "ccccccccccc"), None, "the last has no next");
    assert_eq!(after(&ids, "zzzzzzzzzzz"), None, "not in the list");
}

#[test]
fn watch_urls_need_a_valid_id_and_encode_the_list() {
    assert_eq!(
        watch_url("dQw4w9WgXcQ", Some("PL_x-1")).as_deref(),
        Some("/ui/watch?v=dQw4w9WgXcQ&list=PL_x-1")
    );
    assert_eq!(
        watch_url("dQw4w9WgXcQ", None).as_deref(),
        Some("/ui/watch?v=dQw4w9WgXcQ")
    );
    assert_eq!(watch_url("bad id", None), None);
}

#[test]
fn autoplay_follows_the_queue_then_the_related_videos() {
    use crate::playlist_queue::{PlaylistQueue, QueueEntry};
    let entry = |id: &str| QueueEntry {
        id: id.to_owned(),
        title: id.to_owned(),
        thumbnail: None,
        duration: None,
    };
    let queue = PlaylistQueue {
        list: "PLq".to_owned(),
        name: "Q".to_owned(),
        entries: vec![entry("aaaaaaaaaaa"), entry("bbbbbbbbbbb")],
    };
    let streams = Streams {
        related_streams: vec![model::StreamItem {
            url: Some("/watch?v=rrrrrrrrrrr".to_owned()),
            ..model::StreamItem::default()
        }],
        ..Streams::default()
    };
    assert_eq!(
        next_watch_url("aaaaaaaaaaa", Some(&queue), &streams).as_deref(),
        Some("/ui/watch?v=bbbbbbbbbbb&list=PLq"),
        "the next queue entry, in the queue"
    );
    assert_eq!(
        next_watch_url("bbbbbbbbbbb", Some(&queue), &streams).as_deref(),
        Some("/ui/watch?v=rrrrrrrrrrr"),
        "after the last entry, the first related video"
    );
    assert_eq!(
        next_watch_url("aaaaaaaaaaa", None, &streams).as_deref(),
        Some("/ui/watch?v=rrrrrrrrrrr"),
        "without a queue, the first related video"
    );
}
