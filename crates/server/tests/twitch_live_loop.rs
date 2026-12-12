//! Tests for one poll round of the Twitch live poller (step sources-2b2b)
//! with a stubbed `Source`: the round applies live answers to the database,
//! writes one feed item per stream start and keeps the stored state when the
//! source fails. They need the test database, so every test is `#[ignore]`;
//! run them with `cargo test -- --ignored`.

use std::future::Future;
use std::sync::Mutex;

use db::TestDb;
use model::source::{ChannelRef, Item, LiveStatus, Playback, Service};
use server::twitch_live_loop::poll_once;

/// A Twitch channel id; only its shape matters here.
const CH1: &str = "100000001";
const CH2: &str = "100000002";

/// A `Source` whose `live_status` answers come from a scripted list and can
/// be told to fail the next round.
#[derive(Default)]
struct StubSource {
    answers: Mutex<Option<Result<Vec<LiveStatus>, String>>>,
    asked: Mutex<Vec<String>>,
}

impl StubSource {
    fn live(&self, statuses: Vec<LiveStatus>) {
        *self.answers.lock().expect("lock") = Some(Ok(statuses));
    }

    fn fail(&self) {
        *self.answers.lock().expect("lock") = Some(Err("twitch is down".to_string()));
    }
}

impl api::Source for StubSource {
    fn service(&self) -> Service {
        Service::Twitch
    }

    fn resolve_channel(
        &self,
        _input: &str,
    ) -> impl Future<Output = Result<ChannelRef, api::SourceError>> + Send {
        std::future::ready(Err(api::SourceError::NotFound))
    }

    fn channel_items(
        &self,
        _channel: &ChannelRef,
    ) -> impl Future<Output = Result<Vec<Item>, api::SourceError>> + Send {
        std::future::ready(Err(api::SourceError::NotFound))
    }

    fn live_status(
        &self,
        channels: &[ChannelRef],
    ) -> impl Future<Output = Result<Vec<LiveStatus>, api::SourceError>> + Send {
        let asked = channels
            .iter()
            .map(|channel| channel.id.clone())
            .collect::<Vec<_>>();
        let mut answers = self.answers.lock().expect("lock");
        let answer = answers.take().unwrap_or_else(|| Ok(Vec::new()));
        drop(answers);
        async move {
            *self.asked.lock().expect("lock") = asked;
            answer.map_err(api::SourceError::Other)
        }
    }

    fn playback(
        &self,
        _item: &Item,
    ) -> impl Future<Output = Result<Playback, api::SourceError>> + Send {
        std::future::ready(Err(api::SourceError::NotFound))
    }
}

fn live(channel_id: &str, title: &str, viewers: i64, started_ms: i64) -> LiveStatus {
    LiveStatus {
        channel_id: channel_id.to_string(),
        live: true,
        title: Some(title.to_string()),
        viewers: Some(viewers),
        started_ms: Some(started_ms),
        ..Default::default()
    }
}

fn offline(channel_id: &str) -> LiveStatus {
    LiveStatus {
        channel_id: channel_id.to_string(),
        live: false,
        ..Default::default()
    }
}

async fn feed_items(db: &db::Db) -> Vec<(String, String)> {
    sqlx::query_as::<_, (String, String)>(
        "SELECT channel_id, video_id FROM feed_items WHERE service = 'twitch' ORDER BY channel_id, video_id",
    )
    .fetch_all(db.pool())
    .await
    .expect("feed items query")
}

#[tokio::test]
#[ignore = "requires test database"]
async fn one_round_stores_live_state_and_writes_one_feed_item() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let user = db
        .create_user("poller", "hash", false)
        .await
        .expect("user")
        .id;
    db.subscribe_twitch(user, CH1, CH1, CH1)
        .await
        .expect("follow inserts");

    let stub = StubSource::default();
    stub.live(vec![live(CH1, "On air", 12, 1_000)]);
    poll_once(db, &stub).await;

    assert_eq!(
        stub.asked.lock().expect("lock").as_slice(),
        [CH1],
        "the poller asks the followed channel"
    );
    let rows = db::twitch_live_for_user(db.pool(), user)
        .await
        .expect("query");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "On air");
    assert_eq!(rows[0].viewers, 12);
    assert_eq!(
        feed_items(db).await,
        vec![(CH1.to_string(), "live-1000".to_string())]
    );

    // A second round with the same started_at posts nothing new.
    stub.live(vec![live(CH1, "On air still", 20, 1_000)]);
    poll_once(db, &stub).await;
    assert_eq!(
        feed_items(db).await,
        vec![(CH1.to_string(), "live-1000".to_string())]
    );
    let rows = db::twitch_live_for_user(db.pool(), user)
        .await
        .expect("query");
    assert_eq!(rows[0].viewers, 20, "the row keeps up with the counts");

    // Going offline deletes the row but keeps the feed item.
    stub.live(vec![offline(CH1)]);
    poll_once(db, &stub).await;
    let rows = db::twitch_live_for_user(db.pool(), user)
        .await
        .expect("query");
    assert!(rows.is_empty());
    assert_eq!(
        feed_items(db).await,
        vec![(CH1.to_string(), "live-1000".to_string())]
    );
}

#[tokio::test]
#[ignore = "requires test database"]
async fn a_failed_round_keeps_the_stored_state() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let user = db
        .create_user("flaky", "hash", false)
        .await
        .expect("user")
        .id;
    db.subscribe_twitch(user, CH1, CH1, CH1)
        .await
        .expect("follow inserts");

    let stub = StubSource::default();
    stub.live(vec![live(CH1, "On air", 12, 1_000)]);
    poll_once(db, &stub).await;

    stub.fail();
    poll_once(db, &stub).await;

    let rows = db::twitch_live_for_user(db.pool(), user)
        .await
        .expect("query");
    assert_eq!(
        rows.len(),
        1,
        "a failed round never flips the channel offline"
    );
    assert_eq!(rows[0].viewers, 12);
    assert_eq!(rows[0].title, "On air");
    assert_eq!(
        feed_items(db).await,
        vec![(CH1.to_string(), "live-1000".to_string())],
        "no second feed item"
    );
}

#[tokio::test]
#[ignore = "requires test database"]
async fn no_follows_means_no_request() {
    let test_db = TestDb::new().await;
    let db = test_db.db();

    let stub = StubSource::default();
    stub.fail();
    poll_once(db, &stub).await;

    assert!(
        stub.asked.lock().expect("lock").is_empty(),
        "nothing to ask when nobody follows Twitch"
    );
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM feed_items WHERE service = 'twitch'")
        .fetch_one(db.pool())
        .await
        .expect("count query");
    assert_eq!(count, 0);
}

#[tokio::test]
#[ignore = "requires test database"]
async fn one_channel_followed_by_two_users_posts_one_item() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let alice = db.create_user("tw1", "hash", false).await.expect("user").id;
    let bob = db.create_user("tw2", "hash", false).await.expect("user").id;
    db.subscribe_twitch(alice, CH1, CH1, CH1)
        .await
        .expect("follow inserts");
    db.subscribe_twitch(bob, CH1, CH1, CH1)
        .await
        .expect("follow inserts");
    db.subscribe_twitch(alice, CH2, CH2, CH2)
        .await
        .expect("follow inserts");

    let stub = StubSource::default();
    stub.live(vec![live(CH1, "Shared", 5, 1_000), offline(CH2)]);
    poll_once(db, &stub).await;

    let asked = stub.asked.lock().expect("lock").clone();
    assert_eq!(
        asked.len(),
        2,
        "each distinct followed channel is asked once"
    );
    assert_eq!(
        feed_items(db).await,
        vec![(CH1.to_string(), "live-1000".to_string())],
        "one item for one stream"
    );
    let alices = db::twitch_live_for_user(db.pool(), alice)
        .await
        .expect("query");
    let bobs = db::twitch_live_for_user(db.pool(), bob)
        .await
        .expect("query");
    assert_eq!(alices.len(), 1);
    assert_eq!(bobs.len(), 1);
}
