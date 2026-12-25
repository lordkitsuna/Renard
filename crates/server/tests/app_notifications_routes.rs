//! `/x/app/v1/notifications` (api-app-4): the channels the user chose, and
//! the new videos and live streams of those channels.

mod common;

use axum::Router;
use axum::http::StatusCode;
use db::{FeedItemRow, TestDb, YoutubeLiveItem};
use serde_json::{Value, json};

use common::accounts::{get_json, put, register, registration_app};

const NEWS: &str = "/x/app/v1/notifications";
const CHANNELS: &str = "/x/app/v1/notifications/channels";
const LOUD: &str = "UC01234567890123456789AB";
const QUIET: &str = "UC5432109876543210AB12CD";
const TWITCH: &str = "1234";
const HOUR_MS: i64 = 3_600_000;

fn now_ms() -> i64 {
    let age = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("the clock is past 1970");
    i64::try_from(age.as_millis()).expect("milliseconds fit")
}

/// The user "alice" following two YouTube channels and a Twitch channel.
async fn alice(test_db: &TestDb) -> (Router, String) {
    let router = registration_app(test_db);
    let auth = format!("Bearer {}", register(router.clone(), "alice").await);
    for (service, channel) in [("youtube", LOUD), ("youtube", QUIET), ("twitch", TWITCH)] {
        sqlx::query(
            "INSERT INTO subscriptions (user_id, service, channel_id) \
             SELECT id, $1, $2 FROM users WHERE username = 'alice'",
        )
        .bind(service)
        .bind(channel)
        .execute(test_db.db().pool())
        .await
        .expect("the subscription is stored");
    }
    (router, auth)
}

async fn choose(router: &Router, auth: &str, service: &str, channel: &str, on: (bool, bool)) {
    let body = json!({ "channels": [
        { "service": service, "channelId": channel, "uploads": on.0, "live": on.1 }
    ]});
    let (status, answer) = put(router.clone(), CHANNELS, &body.to_string(), Some(auth)).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
}

/// Stores a feed item that was discovered a minute ago.
async fn add_item(test_db: &TestDb, service: &str, channel: &str, id: &str, uploaded_ms: i64) {
    let row = FeedItemRow {
        video_id: id.to_owned(),
        uploaded_ms,
        payload: json!({ "title": id, "uploaded": uploaded_ms }),
    };
    let db = test_db.db();
    db.upsert_feed_items(channel, &[row])
        .await
        .expect("the item is stored");
    sqlx::query(
        "UPDATE feed_items SET discovered_at = now() - interval '1 minute', service = $1 \
         WHERE channel_id = $2 AND video_id = $3",
    )
    .bind(service)
    .bind(channel)
    .bind(id)
    .execute(db.pool())
    .await
    .expect("the item is dated");
}

async fn go_live_on_youtube(test_db: &TestDb, channel: &str, id: &str, started_ms: i64) {
    let live = YoutubeLiveItem {
        video_id: id.to_owned(),
        ..Default::default()
    };
    test_db
        .db()
        .replace_youtube_live(channel, &[live], started_ms)
        .await
        .expect("the live stream is stored");
}

/// A `since` that many milliseconds ago.
fn ago(ms: i64) -> String {
    format!("{NEWS}?since={}", (now_ms() - ms) * 1000)
}

async fn news(router: &Router, path: &str, auth: &str) -> Value {
    let (status, answer) = get_json(router.clone(), path, Some(auth)).await;
    assert_eq!(status, StatusCode::OK, "{path}: {answer}");
    answer
}

fn told(answer: &Value) -> Vec<(&str, &str)> {
    answer["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| {
            let text = |key: &str| item[key].as_str().expect("text");
            (text("id"), text("kind"))
        })
        .collect()
}

#[tokio::test]
#[ignore = "requires test database"]
async fn only_chosen_channels_are_told_about() {
    let test_db = TestDb::new().await;
    let (router, auth) = alice(&test_db).await;
    let hour_ago = now_ms() - HOUR_MS;
    add_item(&test_db, "youtube", LOUD, "loud-video", hour_ago).await;
    add_item(&test_db, "youtube", QUIET, "quiet-video", hour_ago).await;
    let since = ago(HOUR_MS);
    assert!(told(&news(&router, &since, &auth).await).is_empty());

    choose(&router, &auth, "youtube", LOUD, (true, false)).await;
    let answer = news(&router, &since, &auth).await;
    assert_eq!(told(&answer), [("loud-video", "video")]);

    let next = format!("{NEWS}?since={}", answer["cursor"].as_str().expect("text"));
    assert!(told(&news(&router, &next, &auth).await).is_empty(), "once");
}

#[tokio::test]
#[ignore = "requires test database"]
async fn old_and_upcoming_videos_are_no_news() {
    let test_db = TestDb::new().await;
    let (router, auth) = alice(&test_db).await;
    choose(&router, &auth, "youtube", LOUD, (true, true)).await;
    let now = now_ms();
    add_item(&test_db, "youtube", LOUD, "last-week", now - 168 * HOUR_MS).await;
    add_item(&test_db, "youtube", LOUD, "tomorrow", now + 24 * HOUR_MS).await;
    add_item(&test_db, "youtube", LOUD, "undated", 0).await;
    assert!(told(&news(&router, &ago(HOUR_MS), &auth).await).is_empty());
}

#[tokio::test]
#[ignore = "requires test database"]
async fn a_youtube_stream_is_told_when_it_starts() {
    let test_db = TestDb::new().await;
    let (router, auth) = alice(&test_db).await;
    let started = now_ms() - 60_000;
    // In the feed for longer than `since`.
    add_item(&test_db, "youtube", LOUD, "stream", started).await;
    sqlx::query("UPDATE feed_items SET discovered_at = now() - interval '1 day'")
        .execute(test_db.db().pool())
        .await
        .expect("the item is dated");
    go_live_on_youtube(&test_db, LOUD, "stream", started).await;

    choose(&router, &auth, "youtube", LOUD, (true, false)).await;
    let since = ago(HOUR_MS);
    assert!(told(&news(&router, &since, &auth).await).is_empty());
    choose(&router, &auth, "youtube", LOUD, (false, true)).await;
    assert_eq!(
        told(&news(&router, &since, &auth).await),
        [("stream", "live")]
    );
    assert!(
        told(&news(&router, &ago(30_000), &auth).await).is_empty(),
        "it started before"
    );
}

#[tokio::test]
#[ignore = "requires test database"]
async fn a_twitch_stream_is_told_while_it_is_live() {
    let test_db = TestDb::new().await;
    let (router, auth) = alice(&test_db).await;
    choose(&router, &auth, "twitch", TWITCH, (true, true)).await;
    let started = now_ms() - 2 * HOUR_MS;
    let id = format!("live-{started}");
    add_item(&test_db, "twitch", TWITCH, &id, started).await;
    let since = ago(HOUR_MS);
    assert!(told(&news(&router, &since, &auth).await).is_empty(), "over");
    sqlx::query(
        "INSERT INTO twitch_live (channel_id, login, title, viewers, started_ms) \
         VALUES ($1, 'someone', 'A stream', 5, $2)",
    )
    .bind(TWITCH)
    .bind(started)
    .execute(test_db.db().pool())
    .await
    .expect("the live stream is stored");
    assert_eq!(
        told(&news(&router, &since, &auth).await),
        [(id.as_str(), "live")]
    );
}

#[tokio::test]
#[ignore = "requires test database"]
async fn the_first_answer_only_tells_where_to_start() {
    let test_db = TestDb::new().await;
    let (router, auth) = alice(&test_db).await;
    choose(&router, &auth, "youtube", LOUD, (true, true)).await;
    add_item(&test_db, "youtube", LOUD, "video", now_ms() - HOUR_MS).await;
    let first = news(&router, NEWS, &auth).await;
    assert!(told(&first).is_empty());
    // An item found just now may have open transactions beside it: later.
    let next = format!("{NEWS}?since={}", first["cursor"].as_str().expect("text"));
    let second = news(&router, &next, &auth).await;
    let cursor = |answer: &Value| -> i64 {
        let text = answer["cursor"].as_str().expect("text");
        text.parse().expect("a number")
    };
    assert!(cursor(&second) >= cursor(&first), "it never goes back");

    let (status, _) = get_json(router.clone(), &format!("{NEWS}?since=x"), Some(&auth)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
#[ignore = "requires test database"]
async fn choices_are_per_user_and_need_a_follow() {
    let test_db = TestDb::new().await;
    let (router, auth) = alice(&test_db).await;
    let bob = format!("Bearer {}", register(router.clone(), "bob").await);
    choose(&router, &auth, "youtube", LOUD, (true, false)).await;
    choose(&router, &auth, "twitch", TWITCH, (false, true)).await;
    choose(&router, &bob, "youtube", LOUD, (true, true)).await;

    let (_, chosen) = get_json(router.clone(), CHANNELS, Some(&auth)).await;
    assert_eq!(
        chosen,
        json!({ "channels": [
            { "service": "twitch", "channelId": TWITCH, "uploads": false, "live": true },
            { "service": "youtube", "channelId": LOUD, "uploads": true, "live": false },
        ]})
    );
    let (_, none) = get_json(router.clone(), CHANNELS, Some(&bob)).await;
    assert_eq!(none, json!({ "channels": [] }), "bob follows nobody");

    for path in [NEWS, CHANNELS] {
        let (status, _) = get_json(router.clone(), path, None).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{path}");
    }
    let (status, _) = put(router.clone(), CHANNELS, "[]", Some(&auth)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}
