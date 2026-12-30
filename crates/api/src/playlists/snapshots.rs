//! Video snapshots for playlists: the title, uploader, thumbnail and
//! duration of each added video, fetched through the extractor.
//!
//! decisions-d: one import can name 5,000 videos, so the fetches are paced
//! rather than burst: at most [`SNAPSHOT_CONCURRENCY`] run at once, and
//! each fetch after the first starts [`SNAPSHOT_SPACING`] after the one
//! before it. A single added video starts at once. The fetches belong to
//! the request: when the client goes away the remaining ones are dropped.

use std::sync::Arc;
use std::time::Duration;

use db::PlaylistVideoInput;
use extractor::Extractor;
use model::video_id::VideoId;
use tokio::task::JoinSet;

/// The most snapshot fetches of one request in flight at once.
pub(crate) const SNAPSHOT_CONCURRENCY: usize = 4;
/// The gap between the starts of two snapshot fetches of one request.
pub(crate) const SNAPSHOT_SPACING: Duration = Duration::from_millis(50);
/// How long one snapshot fetch may take before the video is stored bare.
const SNAPSHOT_TIMEOUT: Duration = Duration::from_secs(4);

/// The snapshots of `video_ids`, in their order. A video whose fetch fails
/// or times out is stored with its id only.
pub(crate) async fn snapshot_videos<E>(
    extractor: &Arc<E>,
    video_ids: &[VideoId],
) -> Vec<PlaylistVideoInput>
where
    E: Extractor + Send + Sync + 'static,
{
    let mut snapshots: Vec<Option<PlaylistVideoInput>> = vec![None; video_ids.len()];
    // A dropped request drops the set, which aborts the fetches left.
    let mut fetches = JoinSet::new();
    for (index, video) in video_ids.iter().enumerate() {
        if fetches.len() >= SNAPSHOT_CONCURRENCY
            && let Some(Ok((done, snapshot))) = fetches.join_next().await
        {
            snapshots[done] = Some(snapshot);
        }
        if index > 0 {
            tokio::time::sleep(SNAPSHOT_SPACING).await;
        }
        let extractor = Arc::clone(extractor);
        let video = video.clone();
        fetches.spawn(async move { (index, snapshot(extractor.as_ref(), &video).await) });
    }
    while let Some(joined) = fetches.join_next().await {
        if let Ok((done, snapshot)) = joined {
            snapshots[done] = Some(snapshot);
        }
    }
    // A fetch that panicked left its slot empty: that video is stored bare.
    video_ids
        .iter()
        .zip(snapshots)
        .map(|(video, snapshot)| snapshot.unwrap_or_else(|| snapshot_fallback(video)))
        .collect()
}

/// One video's snapshot, or the bare id when the fetch fails or is slow.
async fn snapshot<E>(extractor: &E, video: &VideoId) -> PlaylistVideoInput
where
    E: Extractor + Send + Sync + 'static,
{
    match tokio::time::timeout(SNAPSHOT_TIMEOUT, extractor.streams(video)).await {
        Ok(Ok(streams)) => PlaylistVideoInput {
            video_id: video.as_str().to_owned(),
            title: streams.title,
            uploader_name: streams.uploader,
            uploader_url: streams.uploader_url,
            thumbnail_url: streams.thumbnail_url,
            duration: Some(streams.duration),
        },
        _ => snapshot_fallback(video),
    }
}

fn snapshot_fallback(video: &VideoId) -> PlaylistVideoInput {
    PlaylistVideoInput {
        video_id: video.as_str().to_owned(),
        title: None,
        uploader_name: None,
        uploader_url: None,
        thumbnail_url: None,
        duration: None,
    }
}

#[cfg(test)]
#[path = "snapshots_tests.rs"]
mod snapshots_tests;
