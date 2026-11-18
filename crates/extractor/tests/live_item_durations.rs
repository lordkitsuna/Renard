//! End-to-end duration tests for lockup-based lists against YouTube
//! (network access required): channel videos, playlist items and related
//! streams must carry real durations (Piped reports `-1` for unknown ones).
//!
//! Run with `cargo test -p extractor -- --ignored`.

use std::path::Path;

use extractor::{Extractor, RustyPipeExtractor};
use model::search::ContentItem;
use model::video_id::VideoId;

/// Google for Developers' uploads channel (30 normal videos).
const GOOGLE_DEVS_UPLOADS_CHANNEL: &str = "UCX6OQ3DkcsbYNE6H8uQQuVA";
/// A public playlist with over 100 videos, used by rustypipe's own tests.
const PLAYLIST: &str = "PLbZIPy20-1pN7mqjckepWF78ndb6ci_qi";
/// A normal (non-live) stream for the related-streams check.
const STREAM: &str = "dQw4w9WgXcQ";

fn extractor() -> RustyPipeExtractor {
    RustyPipeExtractor::new(Path::new(".agent-tmp/rp-storage")).expect("rustypipe client builds")
}

/// `(total, positive, negative)` for a list of stream durations.
fn duration_stats(durations: &[i64]) -> (usize, usize, usize) {
    let positive = durations.iter().filter(|&&d| d > 0).count();
    let negative = durations.iter().filter(|&&d| d < 0).count();
    (durations.len(), positive, negative)
}

/// At least 80% of the items carry a positive duration and every negative
/// duration is the Piped `-1` convention.
fn assert_mostly_durable(durations: &[i64]) {
    assert!(!durations.is_empty(), "items returned");
    let (total, positive, negative) = duration_stats(durations);
    for &d in durations {
        assert!(d > 0 || d == -1, "unexpected duration {d}");
    }
    assert!(
        (positive as u64) * 5 >= (total as u64) * 4,
        "only {positive} of {total} items have a duration ({negative} are -1)"
    );
}

fn stream_durations(items: &[ContentItem]) -> Vec<i64> {
    items
        .iter()
        .filter_map(|item| match item {
            ContentItem::Stream(stream) => Some(stream.duration),
            _ => None,
        })
        .collect()
}

#[tokio::test]
#[ignore = "requires network access to YouTube"]
async fn net_channel_videos_have_durations() {
    let channel = extractor()
        .channel(GOOGLE_DEVS_UPLOADS_CHANNEL)
        .await
        .expect("channel works");
    let durations = stream_durations(&channel.related_streams);
    assert_mostly_durable(&durations);
}

#[tokio::test]
#[ignore = "requires network access to YouTube"]
async fn net_playlist_items_have_durations() {
    let playlist = extractor()
        .playlist(PLAYLIST)
        .await
        .expect("playlist works");
    let durations = stream_durations(&playlist.related_streams);
    assert_mostly_durable(&durations);
}

#[tokio::test]
#[ignore = "requires network access to YouTube"]
async fn net_related_streams_have_durations() {
    let video_id = VideoId::try_new(STREAM).expect("valid video ID");
    let streams = extractor().streams(&video_id).await.expect("streams works");
    let durations: Vec<i64> = streams.related_streams.iter().map(|s| s.duration).collect();
    assert_mostly_durable(&durations);
}
