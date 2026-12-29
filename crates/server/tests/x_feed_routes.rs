//! Integration tests for the /x feed-contract routes: /x/feed (discovery
//! order with an opaque cursor), /x/streams/{service}/{id} and
//! /x/subscriptions. All of them need the test database and are marked
//! ignored.

mod common;

use std::time::{SystemTime, UNIX_EPOCH};

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use extractor::{ExtractError, Extractor};
use model::channel::{Channel, ChannelTabPage, StreamsPage};
use model::comments::CommentsPage;
use model::music_search::MusicSearchKind;
use model::playlist::Playlist;
use model::search::{SearchFilter, SearchResult};
use model::streams::{PipedStream, StreamItem, Streams};
use model::video_id::VideoId;
use relay::RelayConfig;
use serde_json::{Value, json};
use server::app::app_with_database;
use server::server_config::ServerConfig;

use common::accounts::{get_json, post, register};
use db::{FeedItemRow, TestDb};
use tower::ServiceExt;

const CHANNEL_A: &str = "UC01234567890123456789AB";
const CHANNEL_B: &str = "UC5432109876543210AB12CD";

/// An extractor whose `streams` returns the configured `Streams` and whose
/// `channel` always succeeds, so /subscribe works; every other method
/// mirrors `common::StubExtractor`.
pub struct XStreamsExtractor {
    pub streams: Streams,
}

impl Extractor for XStreamsExtractor {
    async fn streams(&self, _video_id: &VideoId) -> Result<Streams, ExtractError> {
        Ok(self.streams.clone())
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
        Ok(Channel {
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

/// A registration-enabled router backed by the test database and `extractor`.
fn db_app(test_db: &TestDb, extractor: XStreamsExtractor) -> Router {
    let mut config = ServerConfig::default();
    config.accounts.registration_enabled = true;
    app_with_database(
        &config,
        extractor,
        RelayConfig::default(),
        Some(test_db.db().clone()),
    )
}

/// An extractor with no streams; the /x tests that only touch the database
/// never call `streams`.
fn db_extractor() -> XStreamsExtractor {
    XStreamsExtractor {
        streams: Streams::default(),
    }
}

/// POSTs /subscribe with the given channel id.
async fn subscribe(
    router: Router,
    token: &str,
    channel_id: &str,
) -> (StatusCode, serde_json::Value) {
    post(
        router,
        "/subscribe",
        &json!({"channelId": channel_id}).to_string(),
        Some(token),
    )
    .await
}

/// The JSON body of GET /x/feed with the given extra query string.
/// GETs /x/feed. A full page of 100 items is far larger than the body cap
/// of `common::accounts::get_json`, so this reads the response with its own,
/// much larger limit.
async fn x_feed(test_db: &TestDb, token: &str, extra: &str) -> (StatusCode, Value) {
    let request = Request::builder()
        .method("GET")
        .uri(format!("/x/feed?authToken={token}{extra}"))
        .body(Body::empty())
        .expect("the request builds");
    let response = db_app(test_db, db_extractor())
        .oneshot(request)
        .await
        .expect("the request succeeds");
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 16 * 1024 * 1024)
        .await
        .expect("the body reads");
    let value = serde_json::from_slice(&bytes).expect("the body is JSON");
    (status, value)
}

/// GETs /x/subscriptions.
async fn x_subscriptions(test_db: &TestDb, token: &str) -> (StatusCode, Value) {
    get_json(
        db_app(test_db, db_extractor()),
        &format!("/x/subscriptions?authToken={token}"),
        None,
    )
    .await
}

/// Inserts one feed_items row with the given explicit `discovered_at` SQL
/// expression (e.g. `now() - INTERVAL '1 day'`).
async fn seed_item(
    test_db: &TestDb,
    channel_id: &str,
    video_id: &str,
    uploaded_ms: i64,
    discovered: &str,
) {
    let item = StreamItem {
        title: Some(format!("{video_id} title")),
        uploaded: uploaded_ms,
        ..Default::default()
    };
    let payload = serde_json::to_string(&item)
        .expect("the item serializes")
        .replace('\'', "''");
    let sql = format!(
        "INSERT INTO feed_items (service, channel_id, video_id, uploaded_ms, payload, discovered_at) \
         VALUES ('youtube', '{channel_id}', '{video_id}', {uploaded_ms}, '{payload}', {discovered})"
    );
    sqlx::query(sqlx::AssertSqlSafe(sql))
        .execute(test_db.db().pool())
        .await
        .expect("the item row inserts");
}

/// Ensures a channel_feed_state row exists for the given channel.
async fn ensure_feed_state(test_db: &TestDb, channel_id: &str) {
    let sql = format!(
        "INSERT INTO channel_feed_state (service, channel_id, last_refresh_at) \
         VALUES ('youtube', '{channel_id}', now()) \
         ON CONFLICT (service, channel_id) DO NOTHING"
    );
    sqlx::query(sqlx::AssertSqlSafe(sql))
        .execute(test_db.db().pool())
        .await
        .expect("the state row upserts");
}

/// The epoch millis for `now()` on the local clock.
fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|age| age.as_millis() as i64)
        .expect("the clock is after the epoch")
}

#[tokio::test]
#[ignore = "requires test database"]
async fn x_feed_orders_by_discovery_and_pages_without_gaps_or_dups() {
    let test_db = TestDb::new().await;
    let token = register(db_app(&test_db, db_extractor()), "alice").await;
    for channel in [CHANNEL_A, CHANNEL_B] {
        let (status, _value) = subscribe(db_app(&test_db, db_extractor()), &token, channel).await;
        assert_eq!(status, StatusCode::OK, "the subscribe succeeds");
    }
    // Inserted out of order with fixed timestamps so the four recent items
    // tie on discovered_at; the expected discovery order is
    // z1, then a, b, c, d (a tie broken by video id).
    seed_item(&test_db, CHANNEL_A, "z1", 100, "'2026-01-01 00:00:00'").await;
    seed_item(&test_db, CHANNEL_A, "b", 300, "'2026-01-02 00:00:00'").await;
    seed_item(&test_db, CHANNEL_A, "a", 200, "'2026-01-02 00:00:00'").await;
    seed_item(&test_db, CHANNEL_B, "d", 400, "'2026-01-02 00:00:00'").await;
    seed_item(&test_db, CHANNEL_B, "c", 300, "'2026-01-02 00:00:00'").await;

    let mut seen = Vec::new();
    let mut cursor = String::new();
    for round in 0..3 {
        let extra = if cursor.is_empty() {
            "&limit=2".to_string()
        } else {
            format!("&limit=2&cursor={cursor}")
        };
        let (status, body) = x_feed(&test_db, &token, &extra).await;
        assert_eq!(status, StatusCode::OK, "the page fetches");
        let next = body["nextCursor"].as_str().map(str::to_string);
        let ids: Vec<String> = body["items"]
            .as_array()
            .expect("an items array")
            .iter()
            .map(|item| item["id"].as_str().expect("an id").to_string())
            .collect();
        seen.extend(ids);
        if round < 2 {
            cursor = next.expect("a full page has a next cursor");
            assert!(
                cursor
                    .chars()
                    .next()
                    .is_some_and(|first| first.is_ascii_digit())
                    && cursor.contains(".youtube."),
                "the cursor is micros.youtube.id: {cursor}"
            );
        } else {
            assert!(next.is_none(), "the last page has no next cursor");
        }
    }
    assert_eq!(
        seen,
        vec!["z1", "a", "b", "c", "d"],
        "the pages cover every item exactly once, in discovery order"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn x_feed_since_filters_by_discovered_at() {
    let test_db = TestDb::new().await;
    let token = register(db_app(&test_db, db_extractor()), "alice").await;
    let (status, _value) = subscribe(db_app(&test_db, db_extractor()), &token, CHANNEL_A).await;
    assert_eq!(status, StatusCode::OK, "the subscribe succeeds");
    seed_item(&test_db, CHANNEL_A, "old", 100, "now() - INTERVAL '5 days'").await;
    seed_item(&test_db, CHANNEL_A, "new", 200, "now() - INTERVAL '1 hour'").await;

    let since = now_ms() - 2 * 24 * 3600 * 1000;
    let (status, body) = x_feed(&test_db, &token, &format!("&since={since}")).await;
    assert_eq!(status, StatusCode::OK, "the feed fetches");
    let ids: Vec<&str> = body["items"]
        .as_array()
        .expect("an items array")
        .iter()
        .map(|item| item["id"].as_str().expect("an id"))
        .collect();
    assert_eq!(
        ids,
        vec!["new"],
        "only items discovered after since are served"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn x_feed_reupsert_keeps_discovered_at() {
    let test_db = TestDb::new().await;
    let token = register(db_app(&test_db, db_extractor()), "alice").await;
    let (status, _value) = subscribe(db_app(&test_db, db_extractor()), &token, CHANNEL_A).await;
    assert_eq!(status, StatusCode::OK, "the subscribe succeeds");
    seed_item(&test_db, CHANNEL_A, "keep", 100, "now() - INTERVAL '1 day'").await;

    test_db
        .db()
        .upsert_feed_items(
            CHANNEL_A,
            &[FeedItemRow {
                video_id: "keep".to_string(),
                uploaded_ms: 500,
                payload: json!({"title": "keep", "uploaded": 500}),
            }],
        )
        .await
        .expect("the re-upsert succeeds");

    let (status, body) = x_feed(&test_db, &token, "").await;
    assert_eq!(status, StatusCode::OK, "the feed fetches");
    let items = body["items"].as_array().expect("an items array");
    assert_eq!(items.len(), 1, "one item is stored");
    let item = &items[0];
    assert_eq!(item["id"].as_str().expect("an id"), "keep");
    assert_eq!(item["uploaded"], 500, "the payload is refreshed");
    let discovered = item["discoveredAt"].as_i64().expect("a discoveredAt");
    let day = 24 * 3600 * 1000;
    assert!(
        now_ms() - 2 * day < discovered && discovered < now_ms() - 12 * 3600 * 1000,
        "discovered_at survives the re-upsert, but got {discovered}"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn x_feed_marks_upcoming_items_and_carries_feed_metadata() {
    let test_db = TestDb::new().await;
    let token = register(db_app(&test_db, db_extractor()), "alice").await;
    let (status, _value) = subscribe(db_app(&test_db, db_extractor()), &token, CHANNEL_A).await;
    assert_eq!(status, StatusCode::OK, "the subscribe succeeds");
    let future = now_ms() + 3600 * 1000;
    let past = now_ms() - 3600 * 1000;
    seed_item(&test_db, CHANNEL_A, "future", future, "now()").await;
    seed_item(&test_db, CHANNEL_A, "past", past, "now()").await;

    let (status, body) = x_feed(&test_db, &token, "").await;
    assert_eq!(status, StatusCode::OK, "the feed fetches");
    let items = body["items"].as_array().expect("an items array");
    assert_eq!(items.len(), 2, "both items are served");
    let by_id = |id: &str| items.iter().find(|item| item["id"] == id).expect("an item");
    let upcoming = by_id("future");
    assert_eq!(upcoming["kind"], "upcoming", "a future upload is upcoming");
    assert_eq!(upcoming["scheduledStartMs"], future);
    assert_eq!(upcoming["service"], "youtube");
    assert_eq!(upcoming["channelId"], CHANNEL_A);
    assert!(upcoming["discoveredAt"].is_i64(), "discoveredAt is set");
    assert!(upcoming["membersOnly"].is_null());
    assert!(upcoming["ageRestricted"].is_null());
    let video = by_id("past");
    assert_eq!(video["kind"], "video", "a past upload is a video");
    assert!(video["scheduledStartMs"].is_null());
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn x_feed_filters_by_channels_and_rejects_bad_entries() {
    let test_db = TestDb::new().await;
    let token = register(db_app(&test_db, db_extractor()), "alice").await;
    for channel in [CHANNEL_A, CHANNEL_B] {
        let (status, _value) = subscribe(db_app(&test_db, db_extractor()), &token, channel).await;
        assert_eq!(status, StatusCode::OK, "the subscribe succeeds");
    }
    seed_item(&test_db, CHANNEL_A, "a1", 100, "now()").await;
    seed_item(&test_db, CHANNEL_A, "a2", 200, "now()").await;
    seed_item(&test_db, CHANNEL_B, "b1", 300, "now()").await;

    let (status, body) = x_feed(&test_db, &token, &format!("&channels=youtube:{CHANNEL_A}")).await;
    assert_eq!(status, StatusCode::OK, "the feed fetches");
    let items = body["items"].as_array().expect("an items array");
    assert_eq!(
        items.len(),
        2,
        "only the requested channel's items are served"
    );
    assert!(
        items.iter().all(|item| item["channelId"] == CHANNEL_A),
        "every item is from the requested channel"
    );

    let both = format!("&channels=youtube:{CHANNEL_A},youtube:{CHANNEL_B}");
    let (status, body) = x_feed(&test_db, &token, &both).await;
    assert_eq!(status, StatusCode::OK, "the feed fetches");
    assert_eq!(
        body["items"].as_array().expect("an items array").len(),
        3,
        "both channels' items are served"
    );

    for entry in ["nocolon", "vimeo:UCaaaaaaaaaaaaaaaaaaaaaaaa", "youtube:"] {
        let (status, body) = x_feed(&test_db, &token, &format!("&channels={entry}")).await;
        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "the entry {entry:?} is rejected"
        );
        assert_eq!(
            body["message"].as_str().expect("a message"),
            "channels entries must look like service:channelId"
        );
    }
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn x_feed_requires_a_session() {
    let test_db = TestDb::new().await;
    let (status, body) = x_feed(&test_db, "", "").await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "no token is rejected");
    assert_eq!(
        body["message"].as_str().expect("a message"),
        "session is a required parameter"
    );

    let (status, _body) = x_feed(&test_db, "garbage", "").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "a bad token is 401");

    let (status, _body) = x_subscriptions(&test_db, "garbage").await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "/x/subscriptions is 401 too"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn x_feed_serves_a_two_item_page() {
    let test_db = TestDb::new().await;
    let token = register(db_app(&test_db, db_extractor()), "alice").await;
    let (status, _value) = subscribe(db_app(&test_db, db_extractor()), &token, CHANNEL_A).await;
    assert_eq!(status, StatusCode::OK, "the subscribe succeeds");
    seed_item(
        &test_db,
        CHANNEL_A,
        "aaa1",
        1_000,
        "now() - INTERVAL '1 hour'",
    )
    .await;
    seed_item(&test_db, CHANNEL_A, "bbb2", 2_000, "now()").await;

    let (status, body) = x_feed(&test_db, &token, "").await;
    assert_eq!(status, StatusCode::OK, "the feed fetches");
    assert!(
        body["nextCursor"].is_null(),
        "a page below the limit has no next cursor"
    );
    let items = body["items"].as_array().expect("an items array");
    assert_eq!(items.len(), 2, "both items are served");
    assert_eq!(items[0]["id"], "aaa1", "the older discovery comes first");
    assert_eq!(items[1]["id"], "bbb2", "the newer discovery comes second");
    for item in items {
        for key in [
            "url",
            "type",
            "title",
            "thumbnail",
            "uploaderName",
            "uploaderUrl",
            "uploaderAvatar",
            "uploadedDate",
            "shortDescription",
            "duration",
            "views",
            "uploaded",
            "uploaderVerified",
            "isShort",
            "service",
            "id",
            "channelId",
            "discoveredAt",
            "kind",
            "scheduledStartMs",
            "membersOnly",
            "ageRestricted",
        ] {
            assert!(item.get(key).is_some(), "{key} is present: {item}");
        }
        assert_eq!(item["service"], "youtube");
        assert_eq!(item["channelId"], CHANNEL_A);
        assert!(item["title"].is_string(), "the title is kept");
        assert!(item["uploaded"].is_i64(), "uploaded is a number");
        assert!(item["discoveredAt"].is_i64(), "discoveredAt is a number");
        assert_eq!(item["kind"], "video", "a past upload is a video");
        assert!(item["scheduledStartMs"].is_null());
        assert!(item["membersOnly"].is_null());
        assert!(item["ageRestricted"].is_null());
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&body).expect("the page serializes")
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn x_feed_validates_the_limit() {
    let test_db = TestDb::new().await;
    let token = register(db_app(&test_db, db_extractor()), "alice").await;
    let (status, _value) = subscribe(db_app(&test_db, db_extractor()), &token, CHANNEL_A).await;
    assert_eq!(status, StatusCode::OK, "the subscribe succeeds");
    for round in 0i64..101 {
        let video_id = format!("v{round:03}");
        seed_item(&test_db, CHANNEL_A, &video_id, round, "now()").await;
    }
    for limit in ["0", "201", "999999"] {
        let (status, body) = x_feed(&test_db, &token, &format!("&limit={limit}")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "limit {limit} is rejected");
        assert_eq!(
            body["message"].as_str().expect("a message"),
            "limit must be between 1 and 200"
        );
    }
    // The default page is 100 of the 101 items, with a next cursor.
    let (status, body) = x_feed(&test_db, &token, "").await;
    assert_eq!(status, StatusCode::OK, "the feed fetches");
    assert_eq!(
        body["items"].as_array().expect("an items array").len(),
        100,
        "the default limit is 100"
    );
    assert!(
        body["nextCursor"].is_string(),
        "a full page has a next cursor"
    );
    // The maximum accepted page returns everything left.
    let (status, body) = x_feed(&test_db, &token, "&limit=200").await;
    assert_eq!(status, StatusCode::OK, "limit 200 is accepted");
    assert_eq!(
        body["items"].as_array().expect("an items array").len(),
        101,
        "limit 200 serves all 101 items"
    );
    assert!(body["nextCursor"].is_null(), "the last page has no cursor");
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn x_feed_rejects_malformed_cursors() {
    let test_db = TestDb::new().await;
    let token = register(db_app(&test_db, db_extractor()), "alice").await;
    for cursor in ["garbage", "1700000000000000.youtube", "1700000000000000..v"] {
        let (status, body) = x_feed(&test_db, &token, &format!("&cursor={cursor}")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{cursor:?} is rejected");
        assert_eq!(
            body["message"].as_str().expect("a message"),
            "invalid cursor"
        );
    }
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn x_subscriptions_report_availability() {
    let test_db = TestDb::new().await;
    let token = register(db_app(&test_db, db_extractor()), "alice").await;
    for channel in [CHANNEL_A, CHANNEL_B] {
        let (status, _value) = subscribe(db_app(&test_db, db_extractor()), &token, channel).await;
        assert_eq!(status, StatusCode::OK, "the subscribe succeeds");
        ensure_feed_state(&test_db, channel).await;
    }
    let name = |channel: &str| {
        format!(
            "UPDATE subscriptions SET name = 'Name {channel}', avatar_url = 'avatar-{channel}' \
             WHERE channel_id = '{channel}'"
        )
    };
    for channel in [CHANNEL_A, CHANNEL_B] {
        sqlx::query(sqlx::AssertSqlSafe(name(channel)))
            .execute(test_db.db().pool())
            .await
            .expect("the name updates");
    }
    let gone = format!(
        "UPDATE channel_feed_state SET gone_since = now() WHERE channel_id = '{CHANNEL_B}'"
    );
    sqlx::query(sqlx::AssertSqlSafe(gone))
        .execute(test_db.db().pool())
        .await
        .expect("the channel marks gone");

    let (status, body) = x_subscriptions(&test_db, &token).await;
    assert_eq!(status, StatusCode::OK, "the subscriptions fetch");
    let items = body.as_array().expect("an array");
    assert_eq!(items.len(), 2, "both subscriptions are listed");
    let by_id = |id: &str| {
        items
            .iter()
            .find(|item| item["id"] == id)
            .expect("an entry")
    };
    let available = by_id(CHANNEL_A);
    assert_eq!(available["service"], "youtube");
    assert_eq!(available["name"], format!("Name {CHANNEL_A}"));
    assert_eq!(available["avatar"], format!("avatar-{CHANNEL_A}"));
    assert_eq!(available["available"], true, "a live channel is available");
    assert!(available["banner"].is_null());
    assert!(available["description"].is_null());
    let gone = by_id(CHANNEL_B);
    assert_eq!(gone["available"], false, "a gone channel is unavailable");
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn x_streams_rejects_other_services_and_bad_ids() {
    let test_db = TestDb::new().await;
    let (status, body) = get_json(
        db_app(&test_db, db_extractor()),
        "/x/streams/dailymotion/abc123def45",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "an unserved service");
    assert_eq!(
        body["message"].as_str().expect("a message"),
        "unsupported service"
    );

    let (status, body) = get_json(
        db_app(&test_db, db_extractor()),
        "/x/streams/youtube/!!!",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "an invalid id is rejected");
    assert_eq!(
        body["message"].as_str().expect("a message"),
        "invalid video ID"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn x_streams_youtube_detail_carries_feed_metadata() {
    let test_db = TestDb::new().await;
    let past = now_ms() - 3600 * 1000;
    let future = now_ms() + 3600 * 1000;
    let live = Streams {
        livestream: true,
        ..Default::default()
    };
    for (streams, kind, uploaded) in [
        (
            Streams {
                title: Some("T".to_string()),
                uploader_url: Some(format!("/channel/{CHANNEL_A}")),
                uploaded: past,
                ..Default::default()
            },
            "video",
            past,
        ),
        (
            Streams {
                uploaded: future,
                ..Default::default()
            },
            "upcoming",
            future,
        ),
        (live, "live", 0),
    ] {
        let extractor = XStreamsExtractor { streams };
        let (status, body) = get_json(
            db_app(&test_db, extractor),
            "/x/streams/youtube/dQw4w9WgXcQ",
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "the detail fetches");
        assert_eq!(body["service"], "youtube");
        assert_eq!(body["id"], "dQw4w9WgXcQ");
        assert_eq!(body["kind"], kind, "the kind is {kind}");
        if kind == "upcoming" {
            assert_eq!(body["scheduledStartMs"], uploaded);
        } else {
            assert!(body["scheduledStartMs"].is_null());
        }
        // lib-1: a video that played is known to be neither; an
        // upcoming one is not checked yet.
        let known = if kind == "upcoming" {
            Value::Null
        } else {
            Value::Bool(false)
        };
        assert_eq!(body["membersOnly"], known, "membersOnly for {kind}");
        assert_eq!(body["ageRestricted"], known, "ageRestricted for {kind}");
    }
    let extractor = XStreamsExtractor {
        streams: Streams {
            uploader_url: Some(format!("/channel/{CHANNEL_A}")),
            ..Default::default()
        },
    };
    let (status, body) = get_json(
        db_app(&test_db, extractor),
        "/x/streams/youtube/dQw4w9WgXcQ",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the detail fetches");
    assert_eq!(
        body["channelId"], CHANNEL_A,
        "the channel id comes from the uploader URL"
    );
    test_db.drop_schema().await;
}

/// True when `url` is a proxied copy of a URL on `host`: it no longer points
/// at that host and carries it as the proxy's `host` parameter.
fn is_proxied(url: &Value, host: &str) -> bool {
    let url = url.as_str().unwrap_or_default();
    !url.starts_with(&format!("https://{host}")) && url.contains(&format!("host={host}"))
}

#[tokio::test]
#[ignore = "requires test database"]
async fn x_routes_route_images_and_media_through_the_proxy() {
    let test_db = TestDb::new().await;
    let token = register(db_app(&test_db, db_extractor()), "alice").await;
    let (status, _value) = subscribe(db_app(&test_db, db_extractor()), &token, CHANNEL_A).await;
    assert_eq!(status, StatusCode::OK, "the subscribe succeeds");
    ensure_feed_state(&test_db, CHANNEL_A).await;
    let avatar = format!(
        "UPDATE subscriptions SET avatar_url = 'https://yt3.ggpht.com/avatar-a' \
         WHERE channel_id = '{CHANNEL_A}'"
    );
    sqlx::query(sqlx::AssertSqlSafe(avatar))
        .execute(test_db.db().pool())
        .await
        .expect("the avatar updates");
    let item = StreamItem {
        title: Some("pictured".to_string()),
        thumbnail: Some("https://i.ytimg.com/vi/aaa1/hqdefault.jpg".to_string()),
        uploader_avatar: Some("https://yt3.ggpht.com/uploader".to_string()),
        uploaded: 1_000,
        ..Default::default()
    };
    let payload = serde_json::to_string(&item)
        .expect("the item serializes")
        .replace('\'', "''");
    let sql = format!(
        "INSERT INTO feed_items (service, channel_id, video_id, uploaded_ms, payload, discovered_at) \
         VALUES ('youtube', '{CHANNEL_A}', 'aaa1', 1000, '{payload}', now())"
    );
    sqlx::query(sqlx::AssertSqlSafe(sql))
        .execute(test_db.db().pool())
        .await
        .expect("the item row inserts");

    let (status, body) = x_feed(&test_db, &token, "").await;
    assert_eq!(status, StatusCode::OK, "the feed fetches");
    let entry = &body["items"][0];
    assert!(
        is_proxied(&entry["thumbnail"], "i.ytimg.com"),
        "the feed thumbnail is proxied: {entry}"
    );
    assert!(
        is_proxied(&entry["uploaderAvatar"], "yt3.ggpht.com"),
        "the feed avatar is proxied: {entry}"
    );

    let (status, body) = x_subscriptions(&test_db, &token).await;
    assert_eq!(status, StatusCode::OK, "the subscriptions fetch");
    let subscription = &body[0];
    assert!(
        is_proxied(&subscription["avatar"], "yt3.ggpht.com"),
        "the subscription avatar is proxied: {subscription}"
    );

    let extractor = XStreamsExtractor {
        streams: Streams {
            thumbnail_url: Some("https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg".to_string()),
            uploader_avatar: Some("https://yt3.ggpht.com/uploader".to_string()),
            video_streams: vec![PipedStream {
                url: Some("https://rr1---sn-x.googlevideo.com/videoplayback?itag=22".to_string()),
                ..Default::default()
            }],
            ..Default::default()
        },
    };
    let (status, body) = get_json(
        db_app(&test_db, extractor),
        "/x/streams/youtube/dQw4w9WgXcQ",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the detail fetches");
    assert!(
        is_proxied(&body["thumbnailUrl"], "i.ytimg.com"),
        "the detail thumbnail is proxied: {body}"
    );
    assert!(
        is_proxied(&body["uploaderAvatar"], "yt3.ggpht.com"),
        "the detail avatar is proxied: {body}"
    );
    assert!(
        is_proxied(
            &body["videoStreams"][0]["url"],
            "rr1---sn-x.googlevideo.com"
        ),
        "the media URL is proxied: {body}"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn x_feed_reports_learned_playability_flags() {
    let test_db = TestDb::new().await;
    let token = register(db_app(&test_db, db_extractor()), "alice").await;
    let (status, _value) = subscribe(db_app(&test_db, db_extractor()), &token, CHANNEL_A).await;
    assert_eq!(status, StatusCode::OK, "the subscribe succeeds");
    ensure_feed_state(&test_db, CHANNEL_A).await;
    for (video, uploaded) in [("aaa1", 1_000), ("bbb2", 2_000), ("ccc3", 3_000)] {
        seed_item(&test_db, CHANNEL_A, video, uploaded, "now()").await;
    }
    // What the cache layer's recorder writes for each upstream answer.
    let recorder = api::ItemFlagsRecorder::new(test_db.db().clone());
    recorder
        .write("aaa1", extractor::Playability::AgeRestricted)
        .await;
    recorder
        .write("bbb2", extractor::Playability::Playable)
        .await;

    let (status, body) = x_feed(&test_db, &token, "").await;
    assert_eq!(status, StatusCode::OK, "the feed fetches");
    let by_id = |id: &str| {
        body["items"]
            .as_array()
            .expect("an item array")
            .iter()
            .find(|item| item["id"] == id)
            .cloned()
            .unwrap_or_else(|| panic!("{id} is in the feed: {body}"))
    };
    let age = by_id("aaa1");
    assert_eq!(age["ageRestricted"], true, "{age}");
    assert!(age["membersOnly"].is_null(), "a refusal sets only its flag");
    let played = by_id("bbb2");
    assert_eq!(played["ageRestricted"], false, "{played}");
    assert_eq!(played["membersOnly"], false, "{played}");
    let unknown = by_id("ccc3");
    assert!(unknown["ageRestricted"].is_null(), "{unknown}");
    assert!(unknown["membersOnly"].is_null(), "{unknown}");

    recorder
        .write("aaa1", extractor::Playability::MembersOnly)
        .await;
    let (_status, body) = x_feed(&test_db, &token, "").await;
    let both = body["items"]
        .as_array()
        .expect("an item array")
        .iter()
        .find(|item| item["id"] == "aaa1")
        .cloned()
        .expect("aaa1 is in the feed");
    assert_eq!(both["ageRestricted"], true, "kept: {both}");
    assert_eq!(both["membersOnly"], true, "added: {both}");
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn x_subscriptions_carry_the_refreshed_channel_display_data() {
    let test_db = TestDb::new().await;
    let token = register(db_app(&test_db, db_extractor()), "alice").await;
    let (status, _value) = subscribe(db_app(&test_db, db_extractor()), &token, CHANNEL_A).await;
    assert_eq!(status, StatusCode::OK, "the subscribe succeeds");
    let (_status, before) = x_subscriptions(&test_db, &token).await;
    assert!(before[0]["banner"].is_null(), "{before}");
    assert!(before[0]["description"].is_null(), "{before}");

    test_db
        .db()
        .upsert_channel_meta(&db::ChannelMetaRow {
            service: "youtube".to_owned(),
            channel_id: CHANNEL_A.to_owned(),
            name: Some("Fresh name".to_owned()),
            handle: None,
            avatar_url: Some("https://yt3.ggpht.com/fresh-avatar".to_owned()),
            banner_url: Some("https://yt3.googleusercontent.com/banner".to_owned()),
            description: Some("All about channel A".to_owned()),
        })
        .await
        .expect("the display data stores");

    let (status, body) = x_subscriptions(&test_db, &token).await;
    assert_eq!(status, StatusCode::OK, "the subscriptions fetch");
    let channel = &body[0];
    assert_eq!(channel["name"], "Fresh name", "{channel}");
    assert_eq!(channel["description"], "All about channel A", "{channel}");
    assert!(
        is_proxied(&channel["banner"], "yt3.googleusercontent.com"),
        "{channel}"
    );
    assert!(is_proxied(&channel["avatar"], "yt3.ggpht.com"), "{channel}");
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn youtube_live_streams_show_in_the_feed_and_the_live_list() {
    let test_db = TestDb::new().await;
    let token = register(db_app(&test_db, db_extractor()), "alice").await;
    let (status, _value) = subscribe(db_app(&test_db, db_extractor()), &token, CHANNEL_A).await;
    assert_eq!(status, StatusCode::OK, "the subscribe succeeds");
    ensure_feed_state(&test_db, CHANNEL_A).await;
    seed_item(&test_db, CHANNEL_A, "livelive001", now_ms(), "now()").await;
    seed_item(&test_db, CHANNEL_A, "plainvid001", 1_000, "now()").await;
    test_db
        .db()
        .replace_youtube_live(
            CHANNEL_A,
            &[db::YoutubeLiveItem {
                video_id: "livelive001".to_owned(),
                title: Some("On air".to_owned()),
                viewers: Some(321),
                thumbnail_url: Some("https://i.ytimg.com/vi/livelive001/hq.jpg".to_owned()),
            }],
            12_345,
        )
        .await
        .expect("the live row stores");

    let (status, body) = x_feed(&test_db, &token, "").await;
    assert_eq!(status, StatusCode::OK);
    let items = body["items"].as_array().expect("items");
    let live = items
        .iter()
        .find(|item| item["id"] == "livelive001")
        .expect("the live item");
    assert_eq!(live["kind"], "live", "{live}");
    assert_eq!(live["live"], true);
    assert_eq!(live["viewers"], 321);
    assert_eq!(live["startedMs"], 12_345);
    let plain = items
        .iter()
        .find(|item| item["id"] == "plainvid001")
        .expect("the plain item");
    assert_eq!(plain["kind"], "video");
    assert_eq!(plain["live"], false);

    let (status, value) = get_json(
        db_app(&test_db, db_extractor()),
        &format!("/x/live?authToken={token}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{value}");
    let entry = &value["items"][0];
    assert_eq!(entry["service"], "youtube", "{value}");
    assert_eq!(entry["id"], CHANNEL_A);
    assert_eq!(entry["itemId"], "livelive001");
    assert_eq!(entry["title"], "On air");
    assert_eq!(entry["viewers"], 321);
    assert!(is_proxied(&entry["thumbnail"], "i.ytimg.com"), "{entry}");
    assert!(entry["login"].is_null());
    test_db.drop_schema().await;
}

/// feed-thumb-fallback: every YouTube feed item names its signed
/// `hqdefault` picture, for when its stored custom thumbnail's `sqp`
/// expired; a Twitch item names none.
#[tokio::test]
#[ignore = "requires test database"]
async fn x_feed_items_carry_a_signed_hqdefault_fallback() {
    const SECRET: &str = "feed-thumb-test-secret";
    const VIDEO: &str = "dQw4w9WgXcQ";
    let test_db = TestDb::new().await;
    let token = register(db_app(&test_db, db_extractor()), "alice").await;
    let (status, _value) = subscribe(db_app(&test_db, db_extractor()), &token, CHANNEL_A).await;
    assert_eq!(status, StatusCode::OK, "the subscribe succeeds");
    ensure_feed_state(&test_db, CHANNEL_A).await;
    let item = StreamItem {
        title: Some("custom picture".to_string()),
        thumbnail: Some(format!(
            "https://i.ytimg.com/vi/{VIDEO}/hq720_custom_1.jpg?sqp=old-signature&rs=old"
        )),
        uploaded: 1_000,
        ..Default::default()
    };
    let payload = serde_json::to_string(&item)
        .expect("the item serializes")
        .replace('\'', "''");
    let sql = format!(
        "INSERT INTO feed_items (service, channel_id, video_id, uploaded_ms, payload, discovered_at) \
         VALUES ('youtube', '{CHANNEL_A}', '{VIDEO}', 1000, '{payload}', now())"
    );
    sqlx::query(sqlx::AssertSqlSafe(sql))
        .execute(test_db.db().pool())
        .await
        .expect("the item row inserts");

    let mut config = ServerConfig::default();
    config.accounts.registration_enabled = true;
    config.proxy.hash_secret = Some(SECRET.to_owned());
    let signed_app = || {
        app_with_database(
            &config,
            db_extractor(),
            RelayConfig::default(),
            Some(test_db.db().clone()),
        )
    };
    let (status, feed) = get_json(signed_app(), &format!("/x/feed?authToken={token}"), None).await;
    assert_eq!(status, StatusCode::OK, "the feed fetches");
    let (status, items) = get_json(
        signed_app(),
        &format!("/x/feed/items?authToken={token}&ids=youtube:{CHANNEL_A}:{VIDEO}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the items fetch");
    for entry in [&feed["items"][0], &items["items"][0]] {
        assert!(
            entry["thumbnail"]
                .as_str()
                .is_some_and(|url| url.contains("hq720_custom_1.jpg")),
            "the stored thumbnail is kept: {entry}"
        );
        let fallback = entry["thumbnailFallback"]
            .as_str()
            .unwrap_or_else(|| panic!("a fallback: {entry}"));
        let path = format!("/vi/{VIDEO}/hqdefault.jpg");
        assert!(
            fallback.contains(&format!("{path}?host=i.ytimg.com&qhash=")),
            "the proxied hqdefault: {fallback}"
        );
        assert!(!fallback.contains("sqp"), "no YouTube query: {fallback}");
        let qhash = fallback.rsplit("qhash=").next().unwrap_or_default();
        let expected = proxy::query_hash(
            &[("host".to_owned(), "i.ytimg.com".to_owned())],
            &path,
            SECRET,
        );
        assert!(
            proxy::qhash_matches(Some(qhash), &expected),
            "the proxy accepts its signature: {fallback}"
        );
    }
    test_db.drop_schema().await;
}
