//! The playlist a watch page was opened from (ux-3): `list` names a local
//! playlist by its id or a YouTube playlist (read through the cached
//! extractor). The queue feeds both "autoplay next" and the queue panel
//! beside the player, which shows the playlist's name, the position of the
//! current video and every entry with the current one marked.

use extractor::Extractor;
use maud::{Markup, html};
use model::search::ContentItem;
use uuid::Uuid;

use api::ApiState;

use crate::card::image_src;
use crate::playlist::{v_param, valid_playlist_id};
use crate::urlenc::url_encode;

/// One video of a queue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct QueueEntry {
    /// The YouTube video id.
    pub id: String,
    /// The title, or the id when none is known.
    pub title: String,
    /// The thumbnail URL, when known.
    pub thumbnail: Option<String>,
    /// The length in seconds, when known.
    pub duration: Option<u64>,
}

/// A playlist as the watch page plays it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PlaylistQueue {
    /// The `list` value, kept on every link of the queue.
    pub list: String,
    /// The playlist's name.
    pub name: String,
    /// The videos in order.
    pub entries: Vec<QueueEntry>,
}

impl PlaylistQueue {
    /// The index of `current` in the queue.
    pub(crate) fn position(&self, current: &str) -> Option<usize> {
        self.entries.iter().position(|entry| entry.id == current)
    }

    /// The watch URL of `entry` inside this queue.
    pub(crate) fn watch_url(&self, entry: &QueueEntry) -> String {
        format!(
            "/ui/watch?v={}&list={}",
            url_encode(&entry.id),
            url_encode(&self.list)
        )
    }
}

/// A positive length in seconds.
fn length(seconds: i64) -> Option<u64> {
    u64::try_from(seconds).ok().filter(|seconds| *seconds > 0)
}

/// The queue of `list`; `None` when it cannot be read (an unknown or
/// private list, a storage or extractor failure) or is empty.
pub(crate) async fn load_queue<E>(state: &ApiState<E>, list: &str) -> Option<PlaylistQueue>
where
    E: Extractor + Send + Sync + 'static,
{
    let (name, entries) = if let Ok(local) = Uuid::parse_str(list) {
        let (header, videos) = api::public_user_playlist(state, local).await.ok()??;
        let entries = videos
            .into_iter()
            .map(|video| QueueEntry {
                title: video
                    .title
                    .filter(|title| !title.is_empty())
                    .unwrap_or_else(|| video.video_id.clone()),
                thumbnail: video.thumbnail_url.filter(|url| !url.is_empty()),
                duration: video.duration.and_then(length),
                id: video.video_id,
            })
            .collect();
        (header.name, entries)
    } else {
        if !valid_playlist_id(list) {
            return None;
        }
        let playlist = Box::pin(state.extractor.playlist(list)).await.ok()?;
        let mut entries = Vec::new();
        for item in &playlist.related_streams {
            let ContentItem::Stream(stream) = item else {
                continue;
            };
            let Some(id) = v_param(stream) else {
                continue;
            };
            entries.push(QueueEntry {
                title: stream.title.clone().unwrap_or_else(|| id.clone()),
                thumbnail: stream.thumbnail.clone().filter(|url| !url.is_empty()),
                duration: length(stream.duration),
                id,
            });
        }
        (
            playlist.name.unwrap_or_else(|| "Playlist".to_string()),
            entries,
        )
    };
    let entries: Vec<QueueEntry> = entries
        .into_iter()
        .filter(|entry| model::VideoId::try_new(&entry.id).is_ok())
        .collect();
    (!entries.is_empty()).then(|| PlaylistQueue {
        list: list.to_owned(),
        name,
        entries,
    })
}

/// The queue panel of the watch page: the playlist's name and the position
/// of `current` ("3 / 17"), then every entry as a compact row linking its
/// watch page in the queue, the current one marked and scrolled to.
pub(crate) fn queue_panel(queue: &PlaylistQueue, current: &str) -> Markup {
    let position = queue.position(current);
    let playlist_href = if Uuid::parse_str(&queue.list).is_ok() || valid_playlist_id(&queue.list) {
        Some(format!("/ui/playlist/{}", url_encode(&queue.list)))
    } else {
        None
    };
    html! {
        section class="watch-queue" aria-label="Playlist" {
            header class="queue-head" {
                h2 class="queue-title" {
                    @if let Some(href) = &playlist_href {
                        a href=(href) { (queue.name) }
                    } @else {
                        (queue.name)
                    }
                }
                span class="queue-position" {
                    @if let Some(index) = position {
                        (index + 1) " / " (queue.entries.len())
                    } @else {
                        (crate::format::format_count_noun(
                            u64::try_from(queue.entries.len()).unwrap_or(0),
                            "video",
                            "videos",
                        ))
                    }
                }
            }
            ol class="queue-list" {
                @for (index, entry) in queue.entries.iter().enumerate() {
                    @let is_current = position == Some(index);
                    li class=(if is_current { "queue-item queue-current" } else { "queue-item" })
                        aria-current=[is_current.then_some("true")] {
                        a href=(queue.watch_url(entry)) {
                            span class="queue-index" { (index + 1) }
                            @if let Some(src) = entry.thumbnail.as_deref().and_then(image_src) {
                                img class="queue-thumb" src=(src) alt="" width="96" height="54"
                                    loading="lazy" ;
                            }
                            span class="queue-text" {
                                span class="queue-name" { (entry.title) }
                                @if let Some(seconds) = entry.duration {
                                    span class="queue-length" {
                                        (crate::format::format_duration(seconds))
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
