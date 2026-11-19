//! Tests for the background feed refresher loop: the one-shot cycle and
//! maintenance functions (the spawner is never called; its loop never ends).

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use db::CLAIM_LEASE_SECS;
use db::Db;
use db::FeedItemRow;
use db::TestDb;
use extractor::{ExtractError, Extractor};
use model::channel::{Channel, ChannelTabPage, StreamsPage};
use model::comments::CommentsPage;
use model::music_search::MusicSearchKind;
use model::playlist::Playlist;
use model::search::{SearchFilter, SearchResult};
use model::streams::Streams;
use model::video_id::VideoId;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpListener;

use crate::feed_refresh_loop::{
    CHANNEL_TIMEOUT_SECS, CLAIM_LIMIT, CONCURRENCY, maintain_once, refresh_once,
};
use crate::feed_refresh_tests::{
    bind_listener, http_error_response, item, read_one_request, serve_raw_response, stub,
};

/// A stub extractor whose channel fetch sleeps briefly and counts the number
/// of in-flight calls.
struct SlowStub {
    in_flight: Arc<AtomicUsize>,
    max_in_flight: Arc<AtomicUsize>,
    calls: Arc<AtomicUsize>,
}

impl Extractor for SlowStub {
    async fn streams(&self, _video_id: &VideoId) -> Result<Streams, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn comments(&self, _video_id: &VideoId) -> Result<CommentsPage, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn comments_next(
        &self,
        _video_id: &VideoId,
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

    async fn search_next(&self, _token: &str) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::BadNextPage)
    }

    async fn music_search(
        &self,
        _query: &str,
        _kind: MusicSearchKind,
    ) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn music_search_next(&self, _token: &str) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::BadNextPage)
    }

    async fn suggestions(&self, _query: &str) -> Result<Vec<String>, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn channel(&self, _id: &str) -> Result<Channel, ExtractError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let current = self.in_flight.fetch_add(1, Ordering::SeqCst) + 1;
        let mut seen = self.max_in_flight.load(Ordering::SeqCst);
        while current > seen {
            match self.max_in_flight.compare_exchange_weak(
                seen,
                current,
                Ordering::SeqCst,
                Ordering::SeqCst,
            ) {
                Ok(_) => break,
                Err(actual) => seen = actual,
            }
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
        self.in_flight.fetch_sub(1, Ordering::SeqCst);
        Ok(Channel {
            related_streams: vec![],
            ..Default::default()
        })
    }

    async fn channel_by_name(&self, _name: &str) -> Result<Channel, ExtractError> {
        Err(ExtractError::NotFound)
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
        Err(ExtractError::NotFound)
    }

    async fn playlist_next(&self, _id: &str, _nextpage: &str) -> Result<StreamsPage, ExtractError> {
        Err(ExtractError::NotFound)
    }
}

/// Creates one user subscribed to the channel.
async fn subscribe(db: &Db, username: &str, channel_id: &str) {
    let user = db
        .create_user(username, "hash", true)
        .await
        .expect("the user is created");
    db.subscribe(user.id, "youtube", channel_id)
        .await
        .expect("the subscription stores");
}

/// Moves every channel's next refresh into the past so the claim finds it due.
async fn make_all_due(db: &Db) {
    sqlx::query(
        "UPDATE channel_feed_state \
         SET next_refresh_at = now() - interval '1 minute' \
         WHERE service = 'youtube'",
    )
    .execute(db.pool())
    .await
    .expect("the backdate succeeds");
}

/// The number of youtube feed-state rows.
async fn state_row_count(db: &Db) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM channel_feed_state WHERE service = 'youtube'")
        .fetch_one(db.pool())
        .await
        .expect("the count query succeeds")
}

/// Serves the same raw response to `count` sequential connections.
async fn serve_many(listener: TcpListener, response: String, count: usize) {
    for _ in 0..count {
        let (stream, _addr) = listener.accept().await.expect("a test client connects");
        let mut stream = stream;
        read_one_request(&mut stream).await;
        AsyncWriteExt::write_all(&mut stream, response.as_bytes())
            .await
            .expect("the test server writes");
    }
}

/// The reschedule state of one channel: next refresh in the future, refresh
/// and new-video stamps set, and the current interval.
async fn channel_state_row(db: &Db, channel_id: &str) -> (bool, bool, bool, i64) {
    sqlx::query_as::<_, (bool, bool, bool, i64)>(
        "SELECT next_refresh_at > now(), \
                 last_refresh_at IS NOT NULL, \
                 last_new_video_at IS NOT NULL, \
                 interval_secs \
         FROM channel_feed_state \
         WHERE service = 'youtube' AND channel_id = $1",
    )
    .bind(channel_id)
    .fetch_one(db.pool())
    .await
    .expect("the state row reads")
}

/// The claim lease outlives the worst-case tick: the slowest cycle runs
/// `ceil(CLAIM_LIMIT / CONCURRENCY)` channels back to back at the full
/// per-channel timeout; a crashed refresh must not release its lease
/// before that.
#[test]
fn claim_lease_outlasts_worst_case_tick() {
    let limit = CLAIM_LIMIT;
    let concurrency = CONCURRENCY as i64;
    let batches = (limit + concurrency - 1) / concurrency;
    let worst_case_secs = batches as u64 * CHANNEL_TIMEOUT_SECS + 60;
    assert!(
        CLAIM_LEASE_SECS as u64 >= worst_case_secs,
        "the lease must outlast the worst-case tick (lease {CLAIM_LEASE_SECS} s < {worst_case_secs} s)"
    );
}

#[tokio::test]
#[ignore = "requires test database"]
async fn maintain_once_creates_state_for_subscribed_channels() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    subscribe(db, "alice", "ch-m1").await;
    subscribe(db, "bob", "ch-m2").await;

    maintain_once(db).await;

    assert_eq!(
        state_row_count(db).await,
        2,
        "both channels get a state row"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn maintain_once_removes_state_for_unsubscribed_channels() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let alice = db
        .create_user("alice", "hash", true)
        .await
        .expect("the user is created");
    db.subscribe(alice.id, "youtube", "ch-kept")
        .await
        .expect("the subscription stores");
    db.subscribe(alice.id, "youtube", "ch-orphan")
        .await
        .expect("the subscription stores");

    maintain_once(db).await;
    assert_eq!(
        state_row_count(db).await,
        2,
        "both channels get a state row"
    );

    db.unsubscribe(alice.id, "youtube", "ch-orphan")
        .await
        .expect("the unsubscription stores");

    maintain_once(db).await;

    let remaining: Vec<String> =
        sqlx::query_scalar("SELECT channel_id FROM channel_feed_state WHERE service = 'youtube'")
            .fetch_all(db.pool())
            .await
            .expect("the remaining rows read");
    assert_eq!(
        remaining,
        vec!["ch-kept".to_string()],
        "only the kept row remains"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn maintain_once_deletes_feed_items_older_than_30_days() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let rows = vec![
        FeedItemRow {
            video_id: "vid-keep".to_string(),
            uploaded_ms: 2000,
            payload: serde_json::json!({"url": "/watch?v=vid-keep"}),
        },
        FeedItemRow {
            video_id: "vid-old".to_string(),
            uploaded_ms: 1000,
            payload: serde_json::json!({"url": "/watch?v=vid-old"}),
        },
    ];
    db.upsert_feed_items("ch-ret", &rows)
        .await
        .expect("the items store");
    sqlx::query(
        "UPDATE feed_items \
         SET fetched_at = now() - interval '31 days' \
         WHERE service = 'youtube' AND channel_id = 'ch-ret' AND video_id = 'vid-old'",
    )
    .execute(db.pool())
    .await
    .expect("the raw backdate succeeds");

    maintain_once(db).await;

    let stored = db
        .latest_feed_items(&["ch-ret".to_string()], 10)
        .await
        .expect("the stored items read");
    assert_eq!(stored.len(), 1, "only the fresh item remains");
    assert_eq!(stored[0].video_id, "vid-keep");
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn refresh_once_processes_due_channel_and_reschedules() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    subscribe(db, "alice", "UCtest").await;
    maintain_once(db).await;
    make_all_due(db).await;

    let (listener, base) = bind_listener().await;
    let task = tokio::spawn(serve_raw_response(
        listener,
        http_error_response(500, "Internal Server Error"),
    ));
    let uploads = vec![(
        "UCtest",
        vec![
            item("/watch?v=aaaaaaaaaaa", 2000),
            item("/watch?v=bbbbbbbbbbb", 1000),
        ],
    )];
    let extractor = stub(&uploads, false);
    let claimed = refresh_once(db, &extractor, &reqwest::Client::new(), &base).await;
    let _request = task.await.expect("the server task ends");

    assert_eq!(claimed, 1, "the due channel is claimed");
    assert_eq!(
        extractor.channel_calls.load(Ordering::SeqCst),
        1,
        "the extractor runs once"
    );
    let stored = db
        .latest_feed_items(&["UCtest".to_string()], 10)
        .await
        .expect("the stored items read");
    assert_eq!(stored.len(), 2, "the items are stored");
    assert_eq!(stored[0].video_id, "aaaaaaaaaaa", "newest first");
    let (next_future, refreshed, new_video, interval) = channel_state_row(db, "UCtest").await;
    assert!(next_future, "the next refresh is scheduled in the future");
    assert!(refreshed, "the refresh time is stamped");
    assert!(new_video, "the new-video time is stamped");
    assert_eq!(interval, 900, "a new video halves the interval");
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn refresh_once_extractor_failure_still_reschedules() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    subscribe(db, "alice", "UCfail").await;
    maintain_once(db).await;
    make_all_due(db).await;

    let (listener, base) = bind_listener().await;
    let task = tokio::spawn(serve_raw_response(
        listener,
        http_error_response(500, "Internal Server Error"),
    ));
    let extractor = stub(&[], true);
    let claimed = refresh_once(db, &extractor, &reqwest::Client::new(), &base).await;
    let _request = task.await.expect("the server task ends");

    assert_eq!(claimed, 1, "the failing channel is still claimed");
    assert_eq!(
        extractor.channel_calls.load(Ordering::SeqCst),
        1,
        "the extractor was attempted"
    );
    let stored = db
        .latest_feed_items(&["UCfail".to_string()], 10)
        .await
        .expect("the stored items read");
    assert!(stored.is_empty(), "nothing is stored on failure");
    let (next_future, refreshed, new_video, interval) = channel_state_row(db, "UCfail").await;
    assert!(next_future, "the next refresh is scheduled in the future");
    assert!(refreshed, "the refresh time is stamped");
    assert!(!new_video, "no new-video time is stamped");
    assert_eq!(
        interval, 2700,
        "the no-new-video rule grows the interval by half"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn refresh_once_ignores_channels_not_due() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    subscribe(db, "alice", "UCidle").await;
    maintain_once(db).await;

    let extractor = stub(&[], false);
    let (listener, base) = bind_listener().await;
    let claimed = refresh_once(db, &extractor, &reqwest::Client::new(), &base).await;
    drop(listener);

    assert_eq!(claimed, 0, "nothing due is claimed");
    assert_eq!(
        extractor.channel_calls.load(Ordering::SeqCst),
        0,
        "the extractor is not called"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn refresh_once_claims_at_most_50_per_cycle() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let user = db
        .create_user("alice", "hash", true)
        .await
        .expect("the user is created");
    for index in 0..60 {
        let channel_id = format!("ch-{index:02}");
        db.subscribe(user.id, "youtube", &channel_id)
            .await
            .expect("the subscription stores");
    }
    maintain_once(db).await;
    make_all_due(db).await;

    let (listener, base) = bind_listener().await;
    let task = tokio::spawn(serve_many(
        listener,
        http_error_response(500, "Internal Server Error"),
        60,
    ));
    let extractor = stub(&[], false);
    let first = refresh_once(db, &extractor, &reqwest::Client::new(), &base).await;
    let second = refresh_once(db, &extractor, &reqwest::Client::new(), &base).await;
    task.await.expect("the server task ends");

    assert_eq!(first, 50, "the first cycle claims at most 50");
    assert_eq!(second, 10, "the second cycle claims the rest");
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn refresh_once_runs_at_most_4_channels_at_once() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let user = db
        .create_user("alice", "hash", true)
        .await
        .expect("the user is created");
    for index in 0..6 {
        let channel_id = format!("ch-{index:02}");
        db.subscribe(user.id, "youtube", &channel_id)
            .await
            .expect("the subscription stores");
    }
    maintain_once(db).await;
    make_all_due(db).await;

    let (listener, base) = bind_listener().await;
    let task = tokio::spawn(serve_many(
        listener,
        http_error_response(500, "Internal Server Error"),
        6,
    ));
    let extractor = SlowStub {
        in_flight: Arc::new(AtomicUsize::new(0)),
        max_in_flight: Arc::new(AtomicUsize::new(0)),
        calls: Arc::new(AtomicUsize::new(0)),
    };
    let claimed = refresh_once(db, &extractor, &reqwest::Client::new(), &base).await;
    task.await.expect("the server task ends");

    assert_eq!(claimed, 6, "all due channels are claimed");
    assert_eq!(
        extractor.calls.load(Ordering::SeqCst),
        6,
        "every channel is refreshed"
    );
    let max_in_flight = extractor.max_in_flight.load(Ordering::SeqCst);
    assert!(max_in_flight <= 4, "at most 4 channels run at once");
    assert!(max_in_flight >= 2, "at least 2 channels overlap");
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn refresh_once_gone_channel_is_recorded_not_finished() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    subscribe(db, "alice", "UCgone").await;
    maintain_once(db).await;
    make_all_due(db).await;

    let (listener, base) = bind_listener().await;
    let task = tokio::spawn(serve_raw_response(
        listener,
        http_error_response(404, "Not Found"),
    ));
    let extractor = stub(&[], false);
    let claimed = refresh_once(db, &extractor, &reqwest::Client::new(), &base).await;
    let _request = task.await.expect("the server task ends");

    assert_eq!(claimed, 1, "the due channel is claimed");
    assert_eq!(
        extractor.channel_calls.load(Ordering::SeqCst),
        0,
        "a 404 feed is gone, not an extractor call"
    );
    let (gone_count, gone_since, future, interval) = sqlx::query_as::<_, (i32, bool, bool, i64)>(
        "SELECT gone_count, gone_since IS NOT NULL, next_refresh_at > now(), interval_secs \
             FROM channel_feed_state \
             WHERE service = 'youtube' AND channel_id = $1",
    )
    .bind("UCgone")
    .fetch_one(db.pool())
    .await
    .expect("the state row reads");
    assert_eq!(gone_count, 1, "the gone count increments");
    assert!(gone_since, "the first gone time is stamped");
    assert!(future, "the next refresh is scheduled in the future");
    assert_eq!(interval, 1800, "below the threshold the interval holds");
    let stored = db
        .latest_feed_items(&["UCgone".to_string()], 10)
        .await
        .expect("the stored items read");
    assert!(stored.is_empty(), "nothing is stored");
    test_db.drop_schema().await;
}
