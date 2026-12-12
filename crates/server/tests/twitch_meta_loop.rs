//! lib-3: the hourly Twitch display-data round of the live poller, with a
//! stubbed `ChannelMetaSource`: stale follows are asked for in one batch
//! and stored; fresh ones are not asked again; a failure stores nothing.

use std::future::Future;
use std::sync::Mutex;

use db::TestDb;
use model::source::{ChannelMeta, ChannelRef};
use server::twitch_live_loop::refresh_meta_once;

#[derive(Default)]
struct StubMeta {
    fail: bool,
    asked: Mutex<Vec<String>>,
}

impl api::ChannelMetaSource for StubMeta {
    fn channel_meta(
        &self,
        channels: &[ChannelRef],
    ) -> impl Future<Output = Result<Vec<ChannelMeta>, api::SourceError>> + Send {
        let logins: Vec<String> = channels
            .iter()
            .map(|c| c.login_or_handle.clone().unwrap_or_default())
            .collect();
        self.asked
            .lock()
            .expect("lock")
            .extend(logins.iter().cloned());
        let answer = if self.fail {
            Err(api::SourceError::NotFound)
        } else {
            Ok(channels
                .iter()
                .map(|c| ChannelMeta {
                    channel_id: c.id.clone(),
                    name: Some(format!("{} display", c.id)),
                    handle: c.login_or_handle.clone(),
                    avatar_url: Some(format!("https://static-cdn.jtvnw.net/{}.png", c.id)),
                    banner_url: Some(format!("https://static-cdn.jtvnw.net/{}-banner.png", c.id)),
                    description: Some(format!("about {}", c.id)),
                })
                .collect())
        };
        std::future::ready(answer)
    }
}

#[tokio::test]
#[ignore = "requires test database"]
async fn a_meta_round_stores_stale_follows_once() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let user = db
        .create_user("alice", "hash", false)
        .await
        .expect("user created")
        .id;
    db.subscribe_twitch(user, "100000001", "One", "one_login")
        .await
        .expect("follow");
    db.subscribe_twitch(user, "100000002", "Two", "two_login")
        .await
        .expect("follow");

    let failing = StubMeta {
        fail: true,
        ..Default::default()
    };
    assert_eq!(
        refresh_meta_once(db, &failing).await,
        0,
        "a failure stores nothing"
    );

    let source = StubMeta::default();
    assert_eq!(refresh_meta_once(db, &source).await, 2);
    let mut asked = source.asked.lock().expect("lock").clone();
    asked.sort();
    assert_eq!(asked, ["one_login", "two_login"], "asked by login");
    let ids = ["100000001".to_owned(), "100000002".to_owned()];
    let meta = db.channel_meta("twitch", &ids).await.expect("read");
    assert_eq!(
        meta["100000001"].description.as_deref(),
        Some("about 100000001")
    );
    assert_eq!(meta["100000002"].handle.as_deref(), Some("two_login"));

    let again = StubMeta::default();
    assert_eq!(refresh_meta_once(db, &again).await, 0, "fresh data is kept");
    assert!(again.asked.lock().expect("lock").is_empty());
    test_db.drop_schema().await;
}
