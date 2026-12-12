//! Database tests for channel_meta: upsert keeps fields a later fetch
//! lacks, reads by id, and the stale queue covers subscribed channels only.

use super::*;
use crate::TestDb;

fn meta(service: &str, id: &str, name: Option<&str>, banner: Option<&str>) -> ChannelMetaRow {
    ChannelMetaRow {
        service: service.to_owned(),
        channel_id: id.to_owned(),
        name: name.map(str::to_owned),
        banner_url: banner.map(str::to_owned),
        description: Some(format!("about {id}")),
        ..Default::default()
    }
}

#[tokio::test]
#[ignore = "requires test database"]
async fn upsert_keeps_known_fields_and_reads_by_id() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    db.upsert_channel_meta(&meta("youtube", "UCa", Some("A"), Some("https://b/a")))
        .await
        .expect("stored");
    db.upsert_channel_meta(&meta("youtube", "UCa", Some("A renamed"), None))
        .await
        .expect("updated");
    db.upsert_channel_meta(&meta("twitch", "UCa", Some("T"), None))
        .await
        .expect("other service");

    let ids = ["UCa".to_owned(), "UCmissing".to_owned()];
    let read = db.channel_meta("youtube", &ids).await.expect("read");
    let a = read.get("UCa").expect("UCa is stored");
    assert_eq!(a.name.as_deref(), Some("A renamed"), "a newer value wins");
    assert_eq!(
        a.banner_url.as_deref(),
        Some("https://b/a"),
        "a missing value keeps the stored one"
    );
    assert_eq!(a.description.as_deref(), Some("about UCa"));
    assert!(!read.contains_key("UCmissing"));
    assert!(
        db.channel_meta("youtube", &[])
            .await
            .expect("read")
            .is_empty()
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn the_stale_queue_lists_subscribed_channels_missing_or_old() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let user = db
        .create_user("alice", "hash", false)
        .await
        .expect("user created")
        .id;
    db.subscribe(user, "youtube", "UCfresh").await.expect("sub");
    db.subscribe(user, "youtube", "UCold").await.expect("sub");
    db.subscribe(user, "youtube", "UCnever").await.expect("sub");
    db.subscribe_twitch(user, "12826", "Twitch", "twitch")
        .await
        .expect("follow");
    db.upsert_channel_meta(&meta("youtube", "UCfresh", Some("F"), None))
        .await
        .expect("stored");
    db.upsert_channel_meta(&meta("youtube", "UCold", Some("O"), None))
        .await
        .expect("stored");
    db.upsert_channel_meta(&meta("youtube", "UCunsubscribed", Some("U"), None))
        .await
        .expect("stored");
    sqlx::query(
        "UPDATE channel_meta SET fetched_at = now() - INTERVAL '10 days' \
         WHERE channel_id = 'UCold'",
    )
    .execute(db.pool())
    .await
    .expect("aged");

    let stale = db
        .stale_channel_meta("youtube", 7 * 24, 10)
        .await
        .expect("queue");
    let ids: Vec<&str> = stale.iter().map(|(id, _)| id.as_str()).collect();
    assert_eq!(ids, ["UCnever", "UCold"], "missing first, then oldest");
    let limited = db
        .stale_channel_meta("youtube", 7 * 24, 1)
        .await
        .expect("queue");
    assert_eq!(limited.len(), 1);
    let twitch = db
        .stale_channel_meta("twitch", 24, 10)
        .await
        .expect("queue");
    assert_eq!(
        twitch,
        [("12826".to_owned(), Some("twitch".to_owned()))],
        "the login comes along"
    );
    test_db.drop_schema().await;
}
