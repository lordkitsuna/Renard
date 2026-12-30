//! The pacing of playlist snapshot fetches (decisions-d), on paused time
//! with a fake extractor that records when each fetch started.

use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use extractor::{ExtractError, Extractor};
use model::channel::{Channel, ChannelTabPage, StreamsPage};
use model::comments::CommentsPage;
use model::music_search::MusicSearchKind;
use model::playlist::Playlist;
use model::search::{SearchFilter, SearchResult};
use model::streams::Streams;
use model::video_id::VideoId;
use tokio::time::Instant;

use super::{SNAPSHOT_CONCURRENCY, SNAPSHOT_SPACING, snapshot_videos};

/// Each fetch takes `work`; the starts and the most in flight are kept.
struct Pacer {
    work: Duration,
    starts: Mutex<Vec<Instant>>,
    in_flight: AtomicUsize,
    most_in_flight: AtomicUsize,
}

impl Pacer {
    fn new(work: Duration) -> Arc<Self> {
        Arc::new(Self {
            work,
            starts: Mutex::new(Vec::new()),
            in_flight: AtomicUsize::new(0),
            most_in_flight: AtomicUsize::new(0),
        })
    }

    fn starts(&self) -> Vec<Instant> {
        self.starts
            .lock()
            .expect("the start list is not poisoned")
            .clone()
    }
}

impl Extractor for Pacer {
    async fn streams(&self, id: &VideoId) -> Result<Streams, ExtractError> {
        self.starts
            .lock()
            .expect("the start list is not poisoned")
            .push(Instant::now());
        let now = self.in_flight.fetch_add(1, Ordering::SeqCst) + 1;
        self.most_in_flight.fetch_max(now, Ordering::SeqCst);
        tokio::time::sleep(self.work).await;
        self.in_flight.fetch_sub(1, Ordering::SeqCst);
        Ok(Streams {
            title: Some(format!("title {}", id.as_str())),
            ..Streams::default()
        })
    }

    async fn comments(&self, _id: &VideoId) -> Result<CommentsPage, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn comments_next(
        &self,
        _id: &VideoId,
        _next: &str,
    ) -> Result<CommentsPage, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn search(&self, _q: &str, _f: SearchFilter) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn search_next(&self, _next: &str) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn music_search(
        &self,
        _q: &str,
        _kind: MusicSearchKind,
    ) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn music_search_next(&self, _next: &str) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn suggestions(&self, _q: &str) -> Result<Vec<String>, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn channel(&self, _id: &str) -> Result<Channel, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn channel_by_name(&self, _name: &str) -> Result<Channel, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn channel_next(&self, _id: &str, _next: &str) -> Result<StreamsPage, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn channel_tab(
        &self,
        _data: &str,
        _next: Option<&str>,
    ) -> Result<ChannelTabPage, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn playlist(&self, _id: &str) -> Result<Playlist, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn playlist_next(&self, _id: &str, _next: &str) -> Result<StreamsPage, ExtractError> {
        Err(ExtractError::NotFound)
    }
}

/// `count` distinct valid video ids.
fn videos(count: usize) -> Vec<VideoId> {
    (0..count)
        .map(|n| VideoId::try_new(&format!("video{n:06}")).expect("an 11-character id"))
        .collect()
}

#[tokio::test(start_paused = true)]
async fn a_large_batch_is_paced_and_bounded() {
    let extractor = Pacer::new(Duration::from_millis(10));
    let ids = videos(40);
    let snapshots = snapshot_videos(&extractor, &ids).await;
    assert_eq!(snapshots.len(), ids.len(), "one snapshot per video");
    for (snapshot, id) in snapshots.iter().zip(&ids) {
        assert_eq!(snapshot.video_id, id.as_str(), "the order is kept");
        assert_eq!(
            snapshot.title.as_deref(),
            Some(format!("title {}", id.as_str()).as_str()),
            "the fetched title is kept"
        );
    }
    let starts = extractor.starts();
    for pair in starts.windows(2) {
        assert!(
            pair[1] - pair[0] >= SNAPSHOT_SPACING,
            "two fetches start at least {SNAPSHOT_SPACING:?} apart: {:?}",
            pair[1] - pair[0]
        );
    }
}

#[tokio::test(start_paused = true)]
async fn slow_fetches_never_exceed_the_concurrency() {
    let extractor = Pacer::new(Duration::from_secs(2));
    let snapshots = snapshot_videos(&extractor, &videos(12)).await;
    assert_eq!(snapshots.len(), 12, "one snapshot per video");
    let most = extractor.most_in_flight.load(Ordering::SeqCst);
    assert_eq!(
        most, SNAPSHOT_CONCURRENCY,
        "slow fetches fill but never pass the bound"
    );
}

#[tokio::test(start_paused = true)]
async fn a_single_video_starts_at_once() {
    let extractor = Pacer::new(Duration::from_millis(1));
    let started = Instant::now();
    let snapshots = snapshot_videos(&extractor, &videos(1)).await;
    assert_eq!(snapshots.len(), 1, "one snapshot");
    assert_eq!(
        extractor.starts(),
        vec![started],
        "the only fetch is not delayed"
    );
}
