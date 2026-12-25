//! `GET /x/app/v1/feed` (api-app-2): newest upload first with paging, the
//! group and watched filters, and the hand-over to `/x/feed` for syncing.

mod common;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use db::{FeedItemRow, TestDb};
use model::streams::StreamItem;
use serde_json::{Value, json};
use tower::ServiceExt;

use common::accounts::{get_text, post, put_text, register, registration_app};

const PATH: &str = "/x/app/v1/feed";
const CHANNEL_A: &str = "UC01234567890123456789AB";
const CHANNEL_B: &str = "UC5432109876543210AB12CD";

/// Adds a video of `channel` uploaded at `uploaded_ms` to the feed store.
async fn add_video(test_db: &TestDb, channel: &str, id: &str, uploaded_ms: i64) {
    let item = StreamItem {
        title: Some(format!("{id} title")),
        uploaded: uploaded_ms,
        ..Default::default()
    };
    let row = FeedItemRow {
        video_id: id.to_owned(),
        uploaded_ms,
        payload: serde_json::to_value(&item).expect("the item serializes"),
    };
    test_db
        .db()
        .upsert_feed_items(channel, &[row])
        .await
        .expect("the item is stored");
}

/// Subscribes the user `name` to `channel`, in the store: the stub
/// extractor knows no channels.
async fn subscribe(test_db: &TestDb, name: &str, channel: &str) {
    sqlx::query(
        "INSERT INTO subscriptions (user_id, service, channel_id) \
         SELECT id, 'youtube', $2 FROM users WHERE username = $1",
    )
    .bind(name)
    .bind(channel)
    .execute(test_db.db().pool())
    .await
    .expect("the subscription is stored");
}

async fn feed(router: &Router, path: &str, auth: &str) -> Value {
    let request = Request::builder()
        .uri(path)
        .header(header::AUTHORIZATION, auth)
        .body(Body::empty())
        .expect("the request builds");
    let response = router
        .clone()
        .oneshot(request)
        .await
        .expect("the request succeeds");
    let status = response.status();
    // A page of items is larger than the shared helpers read.
    let bytes = to_bytes(response.into_body(), 1024 * 1024)
        .await
        .expect("the body reads");
    let text = String::from_utf8_lossy(&bytes);
    assert_eq!(status, StatusCode::OK, "{path}: {text}");
    serde_json::from_str(&text).expect("JSON")
}

fn ids(page: &Value) -> Vec<&str> {
    page["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| item["id"].as_str().expect("an id"))
        .collect()
}

/// A user following two channels with five videos, two of them uploaded
/// at the same moment.
async fn seeded(test_db: &TestDb) -> (Router, String) {
    let router = registration_app(test_db);
    let auth = format!("Bearer {}", register(router.clone(), "alice").await);
    subscribe(test_db, "alice", CHANNEL_A).await;
    subscribe(test_db, "alice", CHANNEL_B).await;
    // Discovered in another order than uploaded.
    add_video(test_db, CHANNEL_A, "video-new-3", 3_000).await;
    add_video(test_db, CHANNEL_B, "video-old-1", 1_000).await;
    add_video(test_db, CHANNEL_A, "video-mid-b", 2_000).await;
    add_video(test_db, CHANNEL_B, "video-mid-a", 2_000).await;
    add_video(test_db, CHANNEL_B, "video-new-4", 4_000).await;
    (router, auth)
}

#[tokio::test]
#[ignore = "requires test database"]
async fn pages_go_from_the_newest_upload_to_the_oldest() {
    let test_db = TestDb::new().await;
    let (router, auth) = seeded(&test_db).await;
    let mut seen: Vec<String> = Vec::new();
    let mut path = format!("{PATH}?limit=2");
    loop {
        let page = feed(&router, &path, &auth).await;
        seen.extend(ids(&page).into_iter().map(str::to_owned));
        let Some(before) = page["nextBefore"].as_str() else {
            break;
        };
        path = format!("{PATH}?limit=2&before={before}");
    }
    assert_eq!(
        seen,
        [
            "video-new-4",
            "video-new-3",
            "video-mid-a",
            "video-mid-b",
            "video-old-1"
        ],
        "every item once, also across the page break between equal times"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn the_sync_cursor_continues_with_later_discoveries() {
    let test_db = TestDb::new().await;
    let (router, auth) = seeded(&test_db).await;
    let first = feed(&router, &format!("{PATH}?limit=1"), &auth).await;
    let cursor = first["syncCursor"].as_str().expect("a cursor").to_owned();
    let sync = format!("/x/feed?cursor={cursor}");
    assert!(
        ids(&feed(&router, &sync, &auth).await).is_empty(),
        "nothing new yet, although only one item was on the page"
    );
    // An old upload discovered only now still arrives.
    add_video(&test_db, CHANNEL_A, "video-late", 500).await;
    assert_eq!(ids(&feed(&router, &sync, &auth).await), ["video-late"]);
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn filters_by_group_and_watched() {
    let test_db = TestDb::new().await;
    let (router, auth) = seeded(&test_db).await;
    let (status, group) = post(
        router.clone(),
        "/v1/subscriptions/groups",
        &json!({ "title": "News" }).to_string(),
        Some(&auth),
    )
    .await;
    assert!(status.is_success(), "{group}");
    let id = group["id"].as_str().expect("a group id");
    let empty = feed(&router, &format!("{PATH}?group={id}"), &auth).await;
    assert!(ids(&empty).is_empty(), "a group without channels");

    let channel = format!("/v1/subscriptions/groups/{id}/channels/{CHANNEL_A}");
    let (status, ..) = put_text(router.clone(), &channel, "", Some(&auth)).await;
    assert!(status.is_success(), "the channel joins the group");
    let grouped = feed(&router, &format!("{PATH}?group={id}"), &auth).await;
    assert_eq!(ids(&grouped), ["video-new-3", "video-mid-b"]);

    sqlx::query(
        "INSERT INTO watch_history (user_id, service, video_id) \
         SELECT id, 'youtube', 'video-new-4' FROM users WHERE username = 'alice'",
    )
    .execute(test_db.db().pool())
    .await
    .expect("the watch is stored");
    let unwatched = feed(&router, &format!("{PATH}?hideWatched=true&limit=1"), &auth).await;
    assert_eq!(ids(&unwatched), ["video-new-3"]);
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn it_shows_only_the_users_own_subscriptions_and_groups() {
    let test_db = TestDb::new().await;
    let (router, alice) = seeded(&test_db).await;
    let bob = format!("Bearer {}", register(router.clone(), "bob").await);
    let page = feed(&router, PATH, &bob).await;
    assert_eq!(
        page,
        json!({ "items": [], "nextBefore": null, "syncCursor": null })
    );
    let body = json!({ "title": "News" }).to_string();
    let (_, group) = post(
        router.clone(),
        "/v1/subscriptions/groups",
        &body,
        Some(&alice),
    )
    .await;
    let path = format!("{PATH}?group={}", group["id"].as_str().expect("a group id"));
    let (status, ..) = get_text(router.clone(), &path, Some(&bob)).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "alice's group");
    for query in ["limit=0", "limit=101", "before=nonsense", "group=x"] {
        let (status, ..) = get_text(router.clone(), &format!("{PATH}?{query}"), Some(&bob)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{query}");
    }
    test_db.drop_schema().await;
}
