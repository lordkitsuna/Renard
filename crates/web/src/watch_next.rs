//! What "autoplay next" plays (prefs-4): the next video of the playlist the
//! watch page was opened from (its [`PlaylistQueue`]), else the first
//! related video. The answer is a same-origin `/ui/watch` URL or nothing.

use model::streams::Streams;

use crate::playlist::v_param;
use crate::playlist_queue::PlaylistQueue;
use crate::urlenc::url_encode;

/// The id after `current` in `ids`, if `current` is there and not last.
pub(crate) fn after<'a>(ids: &'a [String], current: &str) -> Option<&'a str> {
    let index = ids.iter().position(|id| id == current)?;
    ids.get(index + 1).map(String::as_str)
}

/// A watch URL for `id` (and `list`) when `id` is a valid video id.
fn watch_url(id: &str, list: Option<&str>) -> Option<String> {
    model::VideoId::try_new(id).ok()?;
    Some(match list {
        Some(list) => format!("/ui/watch?v={}&list={}", url_encode(id), url_encode(list)),
        None => format!("/ui/watch?v={}", url_encode(id)),
    })
}

/// The next video's watch URL for the page of `current`: the next entry
/// of `queue` (the playlist the page was opened from), else the first
/// related video.
pub(crate) fn next_watch_url(
    current: &str,
    queue: Option<&PlaylistQueue>,
    streams: &Streams,
) -> Option<String> {
    if let Some(queue) = queue {
        let ids: Vec<String> = queue.entries.iter().map(|entry| entry.id.clone()).collect();
        if let Some(next) = after(&ids, current) {
            return watch_url(next, Some(&queue.list));
        }
    }
    streams
        .related_streams
        .iter()
        .filter_map(v_param)
        .find(|id| id != current)
        .and_then(|id| watch_url(&id, None))
}

#[cfg(test)]
#[path = "watch_next_tests.rs"]
mod tests;
