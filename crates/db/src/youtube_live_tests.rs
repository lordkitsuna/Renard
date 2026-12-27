//! Database tests for youtube_live: replace keeps first-seen starts and
//! drops ended streams; reads by video and per user; the watch list.

use super::*;
use crate::{FeedItemRow, TestDb};

fn item(video_id: &str, viewers: i64) -> YoutubeLiveItem {
    YoutubeLiveItem {
        video_id: video_id.to_owned(),
        title: Some(format!("{video_id} title")),
        viewers: Some(viewers),
        thumbnail_url: Some(format!("https://i.ytimg.com/vi/{video_id}/hq.jpg")),
    }
}

#[tokio::test]
#[ignore = "requires test database"]
async fn replace_read_and_watch() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let alice = db
        .create_user("alice", "hash", false)
        .await
        .expect("user")
        .id;
    db.subscribe(alice, "youtube", "UCa").await.expect("sub");
    db.subscribe(alice, "youtube", "UCb").await.expect("sub");

    db.replace_youtube_live(
        "UCa",
        &[item("aaaaaaaaaaa", 10), item("bbbbbbbbbbb", 50)],
        1_000,
    )
    .await
    .expect("stored");
    db.replace_youtube_live("UCb", &[item("ccccccccccc", 30)], 2_000)
        .await
        .expect("stored");
    // A later round: one stream ended, one continues with new viewers.
    db.replace_youtube_live("UCa", &[item("bbbbbbbbbbb", 70)], 5_000)
        .await
        .expect("replaced");

    let ids = ["aaaaaaaaaaa".to_owned(), "bbbbbbbbbbb".to_owned()];
    let by_video = db.youtube_live_by_video(&ids).await.expect("read");
    assert!(
        !by_video.contains_key("aaaaaaaaaaa"),
        "an ended stream is gone"
    );
    let continuing = &by_video["bbbbbbbbbbb"];
    assert_eq!(continuing.started_ms, 1_000, "the first-seen start is kept");
    assert_eq!(continuing.viewers, Some(70));

    db.upsert_channel_meta(&crate::ChannelMetaRow {
        service: "youtube".to_owned(),
        channel_id: "UCa".to_owned(),
        name: Some("Channel A".to_owned()),
        ..Default::default()
    })
    .await
    .expect("meta");
    let mine = db.youtube_live_for_user(alice).await.expect("read");
    let order: Vec<&str> = mine.iter().map(|row| row.video_id.as_str()).collect();
    assert_eq!(order, ["bbbbbbbbbbb", "ccccccccccc"], "busiest first");
    assert_eq!(mine[0].name.as_deref(), Some("Channel A"));

    db.replace_youtube_live("UCb", &[], 6_000)
        .await
        .expect("ended");
    let watch = db
        .youtube_live_watch_list(10_000, 1_000, 1_000, 10)
        .await
        .expect("watch list");
    assert_eq!(
        watch,
        ["UCa"],
        "only channels with live streams, no upcoming items"
    );
    test_db.drop_schema().await;
}

/// fix-live-order: live channels survive the limit whatever their id, and
/// dated items come by nearness to now.
#[tokio::test]
#[ignore = "requires test database"]
async fn the_watch_list_keeps_live_channels_first() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    db.replace_youtube_live("UCzz", &[item("zzzzzzzzzzz", 5)], 1_000)
        .await
        .expect("stored");
    for (channel, video, at) in [
        ("UCaa", "aaaaaaaaaaa", 9_000),
        ("UCbb", "bbbbbbbbbbb", 10_100),
        ("UCcc", "ccccccccccc", 10_500),
    ] {
        let row = FeedItemRow {
            video_id: video.to_owned(),
            uploaded_ms: at,
            payload: serde_json::json!({ "url": format!("/watch?v={video}") }),
        };
        db.upsert_feed_items(channel, &[row])
            .await
            .expect("feed row");
    }
    let watch = db
        .youtube_live_watch_list(10_000, 2_000, 1_000, 3)
        .await
        .expect("watch list");
    assert_eq!(
        watch,
        ["UCzz", "UCbb", "UCcc"],
        "live first, then nearest now"
    );
    test_db.drop_schema().await;
}
