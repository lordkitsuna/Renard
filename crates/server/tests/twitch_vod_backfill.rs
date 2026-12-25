//! twitch-feed-1: the VOD backfill round of the Twitch live poller, with a
//! stubbed `VodListSource`. Each round lists a slice of the follows, every
//! follow comes round within one cycle, and the stored rows have the shape
//! the feed renders as VODs.

use std::future::Future;
use std::sync::Mutex;

use db::TestDb;
use server::twitch_live_loop::{BACKFILL_CYCLE_TICKS, backfill_slice, backfill_vods_once, vod_row};

#[derive(Default)]
struct StubVods {
    throttled: bool,
    asked: Mutex<Vec<String>>,
}

fn vod(id: &str, created_ms: i64) -> api::VodItem {
    api::VodItem {
        id: id.to_owned(),
        title: Some(format!("Broadcast {id}")),
        created_at_ms: Some(created_ms),
        length_seconds: Some(3_600),
        view_count: Some(12),
        thumbnail: Some(format!(
            "https://static-cdn.jtvnw.net/cf_vods/x/{id}/thumb/thumb0-{{width}}x{{height}}.jpg"
        )),
        game: Some("Chess".to_owned()),
    }
}

impl api::VodListSource for StubVods {
    fn recent_vods(
        &self,
        login: &str,
    ) -> impl Future<Output = Result<Vec<api::VodItem>, api::SourceError>> + Send {
        self.asked.lock().expect("lock").push(login.to_owned());
        let answer = if self.throttled {
            Err(api::SourceError::Throttled)
        } else {
            Ok(vec![
                vod(&format!("{login}1"), 2_000),
                vod(&format!("{login}2"), 1_000),
            ])
        };
        std::future::ready(answer)
    }
}

/// Every follow comes round within one cycle, whatever their number.
#[test]
fn every_follow_is_listed_within_one_cycle() {
    for count in [1_usize, 3, 15, 16, 40, 150] {
        let mut seen = vec![false; count];
        for tick in 0..BACKFILL_CYCLE_TICKS {
            for index in backfill_slice(count, tick) {
                seen[index] = true;
            }
        }
        assert!(seen.iter().all(|seen| *seen), "{count} follows");
    }
    assert!(backfill_slice(0, 3).is_empty());
    assert!(
        backfill_slice(1_000, 0).len() <= 10,
        "at most ten requests a round"
    );
}

/// The stored payload is what the feed renders as a VOD: a checked VOD id,
/// the sized thumbnail template, the length and expiry.
#[test]
fn a_vod_row_looks_like_a_looked_up_broadcast() {
    let row = vod_row("chan", &vod("77", 1_700_000_000_000)).expect("a row");
    assert_eq!(row.vod_id, "77");
    assert_eq!(row.uploaded_ms, 1_700_000_000_000);
    assert_eq!(row.payload["vodId"], "77");
    assert_eq!(row.payload["vodChecked"], true);
    assert_eq!(row.payload["duration"], 3_600);
    assert_eq!(row.payload["login"], "chan");
    assert!(
        row.payload["vodThumbnail"]
            .as_str()
            .is_some_and(|url| url.contains("{width}x{height}"))
    );
    assert!(row.payload["expiresAt"].as_i64().is_some());

    let mut short = vod("78", 1);
    short.thumbnail =
        Some("https://vod-secure.twitch.tv/_404/404_processing_{w}x{h}.png".to_owned());
    let row = vod_row("chan", &short).expect("a row");
    assert!(
        row.payload["vodThumbnail"].is_null(),
        "a processing placeholder is not kept"
    );

    let mut undated = vod("79", 1);
    undated.created_at_ms = None;
    assert!(
        vod_row("chan", &undated).is_none(),
        "no publish time, no row"
    );
}

#[tokio::test]
#[ignore = "requires test database"]
async fn a_backfill_round_stores_the_follows_broadcasts() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let user = db
        .create_user("alice", "hash", false)
        .await
        .expect("user created")
        .id;
    db.subscribe_twitch(user, "100000001", "One", "one")
        .await
        .expect("follow");

    let throttled = StubVods {
        throttled: true,
        ..Default::default()
    };
    assert_eq!(backfill_vods_once(db, &throttled, 0).await, 0);

    let source = StubVods::default();
    assert_eq!(backfill_vods_once(db, &source, 0).await, 1);
    assert_eq!(*source.asked.lock().expect("lock"), vec!["one".to_owned()]);
    let ids: Vec<String> = sqlx::query_scalar(
        "SELECT video_id FROM feed_items WHERE service = 'twitch' ORDER BY uploaded_ms DESC",
    )
    .fetch_all(db.pool())
    .await
    .expect("items read");
    assert_eq!(ids, vec!["vod-one1", "vod-one2"]);

    test_db.drop_schema().await;
}
