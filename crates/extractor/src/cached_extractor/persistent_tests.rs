//! Unit tests for the optional persistent (second-level) cache.

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use model::channel::{Channel, ChannelTabPage, StreamsPage};
use model::comments::CommentsPage;
use model::music_search::MusicSearchKind;
use model::playlist::Playlist;
use model::search::{SearchFilter, SearchResult};
use model::streams::Streams;
use model::video_id::VideoId;
use rustypipe::error::Error;
use serde_json::Value;

use crate::extract_error::ExtractError;
use crate::extractor::Extractor;

use super::persistent::{KIND_CHANNEL, KIND_CHANNEL_BY_NAME, KIND_PLAYLIST, KIND_STREAM};
use super::{CacheConfig, CachedExtractor, PersistedEntry, PersistentCache};

const VIDEO_ID: &str = "dQw4w9WgXcQ";

fn video_id() -> VideoId {
    VideoId::try_new(VIDEO_ID).expect("valid video id")
}

/// The result the stub inner extractor returns for the wired methods.
#[derive(Debug, Clone, Copy)]
enum Outcome {
    /// Return a default value.
    Ok,
    /// Return `ExtractError::Throttled`.
    Throttled,
    /// Return `ExtractError::Upstream`.
    Upstream,
    /// Return `ExtractError::NotFound`.
    NotFound,
}

impl Outcome {
    fn as_u8(self) -> u8 {
        match self {
            Outcome::Ok => 0,
            Outcome::Throttled => 1,
            Outcome::Upstream => 2,
            Outcome::NotFound => 3,
        }
    }

    fn from_u8(value: u8) -> Self {
        match value {
            1 => Outcome::Throttled,
            2 => Outcome::Upstream,
            3 => Outcome::NotFound,
            _ => Outcome::Ok,
        }
    }

    /// The error `self` stands for; unreachable for `Outcome::Ok`.
    fn as_error(self) -> ExtractError {
        match self {
            Outcome::Ok => unreachable!("only error outcomes have an error"),
            Outcome::Throttled => ExtractError::Throttled,
            Outcome::Upstream => {
                ExtractError::Upstream(Arc::new(Error::Other(std::borrow::Cow::Borrowed("stub"))))
            }
            Outcome::NotFound => ExtractError::NotFound,
        }
    }
}

type L2Row = (Value, i64);

/// A fake second-level cache over an in-memory map; counters record every
/// read and write and `read_delay` simulates a slow backend.
#[derive(Clone)]
struct FakePersistent {
    rows: Arc<Mutex<HashMap<(String, String), L2Row>>>,
    gets: Arc<AtomicUsize>,
    puts: Arc<AtomicUsize>,
    read_delay: Duration,
}

impl FakePersistent {
    fn new() -> Self {
        Self {
            rows: Arc::new(Mutex::new(HashMap::new())),
            gets: Arc::new(AtomicUsize::new(0)),
            puts: Arc::new(AtomicUsize::new(0)),
            read_delay: Duration::ZERO,
        }
    }

    /// A fake whose `get` sleeps `read_delay` before answering.
    fn with_read_delay(read_delay: Duration) -> Self {
        Self {
            read_delay,
            ..Self::new()
        }
    }

    fn insert(&self, kind: &str, key: &str, payload: Value, age_secs: i64) {
        self.rows
            .lock()
            .expect("fake cache lock")
            .insert((kind.to_owned(), key.to_owned()), (payload, age_secs));
    }

    fn row(&self, kind: &str, key: &str) -> Option<(Value, i64)> {
        self.rows
            .lock()
            .expect("fake cache lock")
            .get(&(kind.to_owned(), key.to_owned()))
            .cloned()
    }

    fn gets(&self) -> usize {
        self.gets.load(Ordering::SeqCst)
    }

    fn puts(&self) -> usize {
        self.puts.load(Ordering::SeqCst)
    }
}

impl PersistentCache for FakePersistent {
    fn get<'a>(
        &'a self,
        kind: &'a str,
        key: &'a str,
    ) -> Pin<Box<dyn Future<Output = Option<PersistedEntry>> + Send + 'a>> {
        let rows = self.rows.clone();
        let gets = self.gets.clone();
        let delay = self.read_delay;
        Box::pin(async move {
            gets.fetch_add(1, Ordering::SeqCst);
            tokio::time::sleep(delay).await;
            rows.lock()
                .expect("fake cache lock")
                .get(&(kind.to_owned(), key.to_owned()))
                .map(|(payload, age_secs)| PersistedEntry {
                    payload: payload.clone(),
                    age_secs: *age_secs,
                })
        })
    }

    fn put<'a>(
        &'a self,
        kind: &'a str,
        key: &'a str,
        payload: &'a Value,
    ) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>> {
        let rows = self.rows.clone();
        let puts = self.puts.clone();
        Box::pin(async move {
            puts.fetch_add(1, Ordering::SeqCst);
            rows.lock()
                .expect("fake cache lock")
                .insert((kind.to_owned(), key.to_owned()), (payload.clone(), 0));
        })
    }
}

/// A stub `Extractor`: the four wired methods return whatever outcome is
/// currently requested (each counting its calls); every other method fails
/// with `NotFound`.
#[derive(Clone)]
struct StubInner {
    outcome: Arc<AtomicU8>,
    streams_calls: Arc<AtomicUsize>,
    channel_calls: Arc<AtomicUsize>,
    channel_by_name_calls: Arc<AtomicUsize>,
    playlist_calls: Arc<AtomicUsize>,
}

/// Handles a test keeps to switch the stub outcome and inspect the
/// counters of the stub and the fake persistent cache.
#[derive(Clone)]
struct Handles {
    outcome: Arc<AtomicU8>,
    streams_calls: Arc<AtomicUsize>,
    channel_calls: Arc<AtomicUsize>,
    channel_by_name_calls: Arc<AtomicUsize>,
    playlist_calls: Arc<AtomicUsize>,
    fake: FakePersistent,
}

impl Handles {
    fn set(&self, outcome: Outcome) {
        self.outcome.store(outcome.as_u8(), Ordering::SeqCst);
    }

    fn streams_calls(&self) -> usize {
        self.streams_calls.load(Ordering::SeqCst)
    }

    fn channel_calls(&self) -> usize {
        self.channel_calls.load(Ordering::SeqCst)
    }

    fn channel_by_name_calls(&self) -> usize {
        self.channel_by_name_calls.load(Ordering::SeqCst)
    }

    fn playlist_calls(&self) -> usize {
        self.playlist_calls.load(Ordering::SeqCst)
    }
}

impl StubInner {
    fn new(fake: FakePersistent) -> (Self, Handles) {
        let outcome = Arc::new(AtomicU8::new(Outcome::Ok.as_u8()));
        let streams_calls = Arc::new(AtomicUsize::new(0));
        let channel_calls = Arc::new(AtomicUsize::new(0));
        let channel_by_name_calls = Arc::new(AtomicUsize::new(0));
        let playlist_calls = Arc::new(AtomicUsize::new(0));
        (
            Self {
                outcome: outcome.clone(),
                streams_calls: streams_calls.clone(),
                channel_calls: channel_calls.clone(),
                channel_by_name_calls: channel_by_name_calls.clone(),
                playlist_calls: playlist_calls.clone(),
            },
            Handles {
                outcome,
                streams_calls,
                channel_calls,
                channel_by_name_calls,
                playlist_calls,
                fake,
            },
        )
    }
}

impl Extractor for StubInner {
    async fn streams(&self, _id: &VideoId) -> Result<Streams, ExtractError> {
        self.streams_calls.fetch_add(1, Ordering::SeqCst);
        self.result(Streams::default())
    }

    async fn comments(&self, _id: &VideoId) -> Result<CommentsPage, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn comments_next(
        &self,
        _id: &VideoId,
        _nextpage: &str,
    ) -> Result<CommentsPage, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn search(
        &self,
        _query: &str,
        _filter: SearchFilter,
    ) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn search_next(&self, _nextpage: &str) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn music_search(
        &self,
        _query: &str,
        _kind: MusicSearchKind,
    ) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn music_search_next(&self, _nextpage: &str) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn suggestions(&self, _query: &str) -> Result<Vec<String>, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn channel(&self, _id: &str) -> Result<Channel, ExtractError> {
        self.channel_calls.fetch_add(1, Ordering::SeqCst);
        self.result(Channel::default())
    }

    /// A `@handle` name answers the channel with that id (the other names
    /// an empty channel without one).
    async fn channel_by_name(&self, name: &str) -> Result<Channel, ExtractError> {
        self.channel_by_name_calls.fetch_add(1, Ordering::SeqCst);
        self.result(Channel {
            id: name.strip_prefix('@').map(str::to_owned),
            ..Channel::default()
        })
    }

    async fn channel_next(&self, _id: &str, _nextpage: &str) -> Result<StreamsPage, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn channel_tab(
        &self,
        _data: &str,
        _nextpage: Option<&str>,
    ) -> Result<ChannelTabPage, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn playlist(&self, _id: &str) -> Result<Playlist, ExtractError> {
        self.playlist_calls.fetch_add(1, Ordering::SeqCst);
        self.result(Playlist::default())
    }

    async fn playlist_next(&self, _id: &str, _nextpage: &str) -> Result<StreamsPage, ExtractError> {
        Err(ExtractError::NotFound)
    }
}

impl StubInner {
    fn result<T>(&self, value: T) -> Result<T, ExtractError> {
        match Outcome::from_u8(self.outcome.load(Ordering::SeqCst)) {
            Outcome::Ok => Ok(value),
            other => Err(other.as_error()),
        }
    }
}

/// A `CachedExtractor` over a stub, with the fake persistent level wired
/// in, plus the test handles.
fn wired(config: CacheConfig, fake: FakePersistent) -> (CachedExtractor<StubInner>, Handles) {
    let (inner, handles) = StubInner::new(fake.clone());
    (
        CachedExtractor::new(inner, config).with_persistent(Arc::new(fake)),
        handles,
    )
}

/// A `CachedExtractor` over a stub with no persistent level.
fn bare(config: CacheConfig) -> (CachedExtractor<StubInner>, Handles) {
    let (inner, handles) = StubInner::new(FakePersistent::new());
    (CachedExtractor::new(inner, config), handles)
}

/// Waits until at most two seconds for the fake to record `expected` puts.
async fn wait_puts(fake: &FakePersistent, expected: usize) {
    let deadline = Instant::now() + Duration::from_secs(2);
    while fake.puts() < expected {
        assert!(Instant::now() < deadline, "expected {expected} puts");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// A default config whose streams fresh TTL is one hour.
fn streams_config() -> CacheConfig {
    CacheConfig {
        streams_ttl: Duration::from_secs(3600),
        ..Default::default()
    }
}

#[tokio::test]
async fn l2_fresh_row_is_served_and_upstream_is_not_called() {
    let fake = FakePersistent::new();
    fake.insert(
        KIND_STREAM,
        VIDEO_ID,
        serde_json::to_value(Streams::default()).expect("serializes"),
        0,
    );
    let (cached, handles) = wired(streams_config(), fake);
    let streams = cached.streams(&video_id()).await.expect("served from L2");
    assert_eq!(streams, Streams::default());
    assert_eq!(handles.fake.gets(), 1);
    assert_eq!(handles.streams_calls(), 0);
}

/// A row written in the cache form serves the display-only fields (chat
/// replay, volume normalisation) that the Piped JSON form drops.
#[tokio::test]
async fn l2_rows_keep_the_internal_display_fields() {
    let original = Streams {
        was_live: true,
        loudness_db: Some(2.0),
        ..Default::default()
    };
    let fake = FakePersistent::new();
    fake.insert(
        KIND_STREAM,
        VIDEO_ID,
        model::in_cache_form(|| serde_json::to_value(&original)).expect("serializes"),
        0,
    );
    let (cached, _handles) = wired(streams_config(), fake);
    let streams = cached.streams(&video_id()).await.expect("served from L2");
    assert_eq!(streams, original);
}

#[tokio::test]
async fn l2_row_older_than_ttl_is_ignored_and_upstream_is_called() {
    let fake = FakePersistent::new();
    fake.insert(
        KIND_STREAM,
        VIDEO_ID,
        serde_json::to_value(Streams::default()).expect("serializes"),
        5_000,
    );
    let (cached, handles) = wired(streams_config(), fake);
    let streams = cached.streams(&video_id()).await.expect("fetched upstream");
    assert_eq!(streams, Streams::default());
    assert_eq!(handles.streams_calls(), 1);
}

#[tokio::test]
async fn l2_miss_then_upstream_success_writes_l2() {
    let (cached, handles) = wired(streams_config(), FakePersistent::new());
    let streams = cached.streams(&video_id()).await.expect("fetched upstream");
    assert_eq!(streams, Streams::default());
    wait_puts(&handles.fake, 1).await;
    let (payload, age_secs) = handles
        .fake
        .row(KIND_STREAM, VIDEO_ID)
        .expect("row persisted");
    assert_eq!(
        payload,
        serde_json::to_value(Streams::default()).expect("serializes")
    );
    assert!((0..=5).contains(&age_secs));
}

#[tokio::test]
async fn upstream_error_falls_back_to_l2_within_max_age() {
    for outcome in [Outcome::Throttled, Outcome::Upstream] {
        let fake = FakePersistent::new();
        fake.insert(
            KIND_STREAM,
            VIDEO_ID,
            serde_json::to_value(Streams::default()).expect("serializes"),
            100_000,
        );
        let (cached, handles) = wired(streams_config(), fake);
        handles.set(outcome);
        let streams = cached.streams(&video_id()).await.expect("served from L2");
        assert_eq!(streams, Streams::default());
        assert_eq!(handles.streams_calls(), 1);
    }
}

#[tokio::test]
async fn upstream_error_with_row_older_than_max_age_propagates() {
    let fake = FakePersistent::new();
    fake.insert(
        KIND_STREAM,
        VIDEO_ID,
        serde_json::to_value(Streams::default()).expect("serializes"),
        700_000,
    );
    let (cached, handles) = wired(streams_config(), fake);
    handles.set(Outcome::Upstream);
    let error = cached.streams(&video_id()).await.expect_err("too old");
    assert!(matches!(error, ExtractError::Upstream(_)));
}

#[tokio::test]
async fn not_found_error_never_uses_l2() {
    let fake = FakePersistent::new();
    // The row is older than the fresh TTL so the fresh check misses it.
    fake.insert(
        KIND_STREAM,
        VIDEO_ID,
        serde_json::to_value(Streams::default()).expect("serializes"),
        100_000,
    );
    let (cached, handles) = wired(streams_config(), fake);
    handles.set(Outcome::NotFound);
    let error = cached.streams(&video_id()).await.expect_err("not found");
    assert!(matches!(error, ExtractError::NotFound));
    assert_eq!(handles.streams_calls(), 1);
    // The row is read once by the fresh check and never as a fallback.
    assert_eq!(handles.fake.gets(), 1);
}

#[tokio::test]
async fn l2_fallback_value_is_not_cached_as_fresh_in_l1() {
    let fake = FakePersistent::new();
    fake.insert(
        KIND_STREAM,
        VIDEO_ID,
        serde_json::to_value(Streams::default()).expect("serializes"),
        100_000,
    );
    let (cached, handles) = wired(streams_config(), fake);
    handles.set(Outcome::Throttled);
    let first = cached.streams(&video_id()).await.expect("served from L2");
    let second = cached.streams(&video_id()).await.expect("served from L2");
    assert_eq!(first, Streams::default());
    assert_eq!(second, Streams::default());
    // Both calls went to the stub and to L2 (fresh check plus fallback
    // each): the fallback never reached L1.
    assert_eq!(handles.streams_calls(), 2);
    assert_eq!(handles.fake.gets(), 4);
}

#[tokio::test]
async fn l2_corrupt_payload_is_treated_as_miss() {
    let fake = FakePersistent::new();
    fake.insert(
        KIND_STREAM,
        VIDEO_ID,
        Value::String("not a Streams object".to_owned()),
        0,
    );
    let (cached, handles) = wired(streams_config(), fake);
    let streams = cached.streams(&video_id()).await.expect("fetched upstream");
    assert_eq!(streams, Streams::default());
    assert_eq!(handles.streams_calls(), 1);
}

#[tokio::test]
async fn l2_slow_or_failing_backend_never_fails_the_request() {
    // The fake takes 600 ms, past the 500 ms read timeout.
    let fake = FakePersistent::with_read_delay(Duration::from_millis(600));
    let (cached, handles) = wired(streams_config(), fake);
    let started = Instant::now();
    let streams = cached.streams(&video_id()).await.expect("not slowed by L2");
    assert_eq!(streams, Streams::default());
    assert_eq!(handles.streams_calls(), 1);
    assert!(started.elapsed() < Duration::from_secs(2));
}

#[tokio::test]
async fn without_persistent_cache_behaviour_is_unchanged() {
    let (cached, handles) = bare(streams_config());
    let streams = cached.streams(&video_id()).await.expect("fetched upstream");
    assert_eq!(streams, Streams::default());
    assert_eq!(handles.streams_calls(), 1);
    handles.set(Outcome::Throttled);
    let error = cached
        .streams(&VideoId::try_new("dQw4w9WgXcR").expect("valid video id"))
        .await
        .expect_err("no L2 to fall back to");
    assert!(matches!(error, ExtractError::Throttled));
}

#[tokio::test]
async fn unwired_methods_never_touch_l2() {
    let (cached, handles) = wired(CacheConfig::default(), FakePersistent::new());
    let id = VideoId::try_new(VIDEO_ID).expect("valid video id");
    cached.streams(&id).await.expect("fetched upstream");
    let error = cached
        .search("query", SearchFilter::All)
        .await
        .expect_err("stub");
    assert!(matches!(error, ExtractError::NotFound));
    assert!(cached.channel_next("id", "page").await.is_err());
    assert!(cached.playlist_next("id", "page").await.is_err());
    // Only the one `streams` call touched the persistent level.
    assert_eq!(handles.fake.gets(), 1);
    wait_puts(&handles.fake, 1).await;
    assert_eq!(handles.fake.puts(), 1);
}

#[tokio::test]
async fn wired_methods_persist_under_their_own_kind() {
    let (cached, handles) = wired(CacheConfig::default(), FakePersistent::new());
    let id = VideoId::try_new(VIDEO_ID).expect("valid video id");
    assert_eq!(cached.streams(&id).await.expect("ok"), Streams::default());
    assert_eq!(
        cached.channel("channel-id").await.expect("ok"),
        Channel::default()
    );
    assert_eq!(
        cached.channel_by_name("channel name").await.expect("ok"),
        Channel::default()
    );
    assert_eq!(
        cached.playlist("playlist-id").await.expect("ok"),
        Playlist::default()
    );
    wait_puts(&handles.fake, 4).await;
    assert!(handles.fake.row(KIND_STREAM, VIDEO_ID).is_some());
    assert!(handles.fake.row(KIND_CHANNEL, "channel-id").is_some());
    assert!(
        handles
            .fake
            .row(KIND_CHANNEL_BY_NAME, "channel name")
            .is_some()
    );
    assert!(handles.fake.row(KIND_PLAYLIST, "playlist-id").is_some());
    assert_eq!(handles.streams_calls(), 1);
    assert_eq!(handles.channel_calls(), 1);
    assert_eq!(handles.channel_by_name_calls(), 1);
    assert_eq!(handles.playlist_calls(), 1);
}

/// A streams answer whose one media link dies at `expire` (epoch seconds).
fn streams_expiring_at(expire: u64) -> Streams {
    Streams {
        audio_streams: vec![model::streams::PipedStream {
            url: Some(format!(
                "https://r1.googlevideo.com/videoplayback?itag=140&expire={expire}"
            )),
            ..Default::default()
        }],
        ..Default::default()
    }
}

fn epoch_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("after 1970")
        .as_secs()
}

/// fix-stream-age: a database row young enough for the fresh TTL can still
/// hold dead links (it is kept in memory for a full TTL more after being
/// loaded); one whose links died is fetched again, never served.
#[tokio::test]
async fn a_row_with_dead_links_is_fetched_again() {
    let fake = FakePersistent::new();
    let dead = streams_expiring_at(epoch_secs() - 60);
    fake.insert(
        KIND_STREAM,
        VIDEO_ID,
        model::in_cache_form(|| serde_json::to_value(&dead)).expect("serializes"),
        0,
    );
    let (cached, handles) = wired(streams_config(), fake);
    let streams = cached.streams(&video_id()).await.expect("fetched upstream");
    assert_eq!(
        streams,
        Streams::default(),
        "the upstream answer, not the row"
    );
    assert_eq!(handles.streams_calls(), 1);
    // The fresh answer replaced it in memory: no second upstream call.
    let again = cached.streams(&video_id()).await.expect("cached");
    assert_eq!(again, Streams::default());
    assert_eq!(handles.streams_calls(), 1);
}

/// fix-stream-age: the error fallback serves rows up to a week old, but
/// for streams only while their links still play.
#[tokio::test]
async fn the_error_fallback_never_serves_dead_links() {
    let fake = FakePersistent::new();
    let dead = streams_expiring_at(epoch_secs() - 60);
    fake.insert(
        KIND_STREAM,
        VIDEO_ID,
        model::in_cache_form(|| serde_json::to_value(&dead)).expect("serializes"),
        100_000,
    );
    let (cached, handles) = wired(streams_config(), fake);
    handles.set(Outcome::Upstream);
    let error = cached.streams(&video_id()).await.expect_err("dead links");
    assert!(matches!(error, ExtractError::Upstream(_)), "{error:?}");

    let fake = FakePersistent::new();
    let alive = streams_expiring_at(epoch_secs() + 3600);
    fake.insert(
        KIND_STREAM,
        VIDEO_ID,
        model::in_cache_form(|| serde_json::to_value(&alive)).expect("serializes"),
        5_000,
    );
    let (cached, handles) = wired(streams_config(), fake);
    handles.set(Outcome::Upstream);
    let streams = cached.streams(&video_id()).await.expect("links still play");
    assert_eq!(streams, alive);
}

/// A channel fetched by its handle is kept under its id too: the
/// `/channel/{id}` page a handle redirects to is answered from memory.
#[tokio::test]
async fn a_channel_by_name_also_fills_the_channel_cache() {
    let (cached, handles) = bare(CacheConfig::default());
    let by_name = cached.channel_by_name("@UCabc").await.expect("ok");
    assert_eq!(
        by_name.id.as_deref(),
        Some("UCabc"),
        "the stub's channel id"
    );
    let by_id = cached.channel("UCabc").await.expect("cached");
    assert_eq!(by_id, by_name, "the same channel under its id");
    assert_eq!(handles.channel_by_name_calls(), 1, "one upstream fetch");
    assert_eq!(handles.channel_calls(), 0, "the id came from the cache");
}
