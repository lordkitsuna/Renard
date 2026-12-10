//! What "autoplay next" plays (prefs-4): the next video of the playlist the
//! watch page was opened from (`list`: a local playlist by its id, else a
//! YouTube playlist through the cached extractor), else the first related
//! video. The answer is a same-origin `/ui/watch` URL or nothing.

use extractor::Extractor;
use model::search::ContentItem;
use model::streams::Streams;
use uuid::Uuid;

use api::ApiState;

use crate::playlist::{v_param, valid_playlist_id};
use crate::urlenc::url_encode;

/// The video ids of the playlist `list`, in order; empty when it cannot be
/// read (an unknown or private list, a storage or extractor failure).
async fn playlist_ids<E>(state: &ApiState<E>, list: &str) -> Vec<String>
where
    E: Extractor + Send + Sync + 'static,
{
    if let Ok(local) = Uuid::parse_str(list) {
        return match api::public_user_playlist(state, local).await {
            Ok(Some((_, videos))) => videos.into_iter().map(|video| video.video_id).collect(),
            _ => Vec::new(),
        };
    }
    if !valid_playlist_id(list) {
        return Vec::new();
    }
    match Box::pin(state.extractor.playlist(list)).await {
        Ok(playlist) => playlist
            .related_streams
            .iter()
            .filter_map(|item| match item {
                ContentItem::Stream(stream) => v_param(stream),
                _ => None,
            })
            .collect(),
        Err(_) => Vec::new(),
    }
}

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

/// The next video's watch URL for the page of `current`.
pub(crate) async fn next_watch_url<E>(
    state: &ApiState<E>,
    current: &str,
    list: Option<&str>,
    streams: &Streams,
) -> Option<String>
where
    E: Extractor + Send + Sync + 'static,
{
    if let Some(list) = list.filter(|list| !list.is_empty()) {
        let ids = playlist_ids(state, list).await;
        if let Some(next) = after(&ids, current) {
            return watch_url(next, Some(list));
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
