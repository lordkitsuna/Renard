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
