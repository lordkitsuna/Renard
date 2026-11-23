//! Integration tests for the Twitch live routes (step sources-2b2b):
//! `GET /x/live` (auth, order, body shape, per-user isolation), the live
//! fields on Twitch items in `/x/feed`, and that Twitch stays out of the
//! Piped `/feed`, `/subscriptions`, `/feed/rss` and the export. All need the
//! test database and are marked ignored.

mod common;

use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use db::{Db, TestDb, TwitchLiveStatus};
use model::channel::{Channel, ChannelTabPage, StreamsPage};
use model::comments::CommentsPage;
use model::music_search::MusicSearchKind;
use model::playlist::Playlist;
use model::search::{SearchFilter, SearchResult};
use model::streams::Streams;
use model::video_id::VideoId;
use relay::RelayConfig;
use serde_json::{Value, json};
use server::app::app_with_database;
use server::server_config::ServerConfig;
use tower::ServiceExt;

use common::accounts::{get_json, register};

/// A Twitch channel id; only its shape matters here.
const CH1: &str = "100000001";
const CH2: &str = "100000002";
/// A YouTube channel id, used to prove the Piped routes still work.
const YT: &str = "UC01234567890123456789AB";

/// An extractor that fails everything except `channel`; nothing in these
/// tests fetches through it, and Twitch never goes through the extractor.
pub struct XEmptyExtractor;

impl extractor::Extractor for XEmptyExtractor {
    async fn streams(&self, _video_id: &VideoId) -> Result<Streams, extractor::ExtractError> {
        Err(extractor::ExtractError::NotFound)
    }

    async fn comments(&self, _video_id: &VideoId) -> Result<CommentsPage, extractor::ExtractError> {
        Err(extractor::ExtractError::NotFound)
    }

    async fn comments_next(
        &self,
        _video_id: &VideoId,
        _nextpage: &str,
    ) -> Result<CommentsPage, extractor::ExtractError> {
        Err(extractor::ExtractError::NotFound)
    }

    async fn search(
        &self,
        _query: &str,
        _filter: SearchFilter,
    ) -> Result<SearchResult, extractor::ExtractError> {
        Err(extractor::ExtractError::NotFound)
    }

    async fn search_next(&self, _token: &str) -> Result<SearchResult, extractor::ExtractError> {
        Err(extractor::ExtractError::BadNextPage)
    }

    async fn music_search(
        &self,
        _query: &str,
        _kind: MusicSearchKind,
    ) -> Result<SearchResult, extractor::ExtractError> {
        Err(extractor::ExtractError::NotFound)
    }

    async fn music_search_next(
        &self,
        _token: &str,
    ) -> Result<SearchResult, extractor::ExtractError> {
        Err(extractor::ExtractError::BadNextPage)
    }

    async fn suggestions(&self, _query: &str) -> Result<Vec<String>, extractor::ExtractError> {
        Err(extractor::ExtractError::NotFound)
    }

    async fn channel(&self, _id: &str) -> Result<Channel, extractor::ExtractError> {
        Ok(Channel::default())
    }

    async fn channel_by_name(&self, _name: &str) -> Result<Channel, extractor::ExtractError> {
        Err(extractor::ExtractError::NotFound)
    }

    async fn channel_next(
        &self,
        _id: &str,
        _nextpage: &str,
    ) -> Result<StreamsPage, extractor::ExtractError> {
        Err(extractor::ExtractError::NotFound)
    }

    async fn channel_tab(
        &self,
        _data: &str,
        _nextpage: Option<&str>,
    ) -> Result<ChannelTabPage, extractor::ExtractError> {
        Err(extractor::ExtractError::NotFound)
    }

    async fn playlist(&self, _id: &str) -> Result<Playlist, extractor::ExtractError> {
        Err(extractor::ExtractError::NotFound)
    }

    async fn playlist_next(
        &self,
        _id: &str,
        _nextpage: &str,
    ) -> Result<StreamsPage, extractor::ExtractError> {
        Err(extractor::ExtractError::NotFound)
    }
}

/// A registration-enabled router backed by the test database.
fn db_app(test_db: &TestDb) -> Router {
    let mut config = ServerConfig::default();
    config.accounts.registration_enabled = true;
    app_with_database(
        &config,
        XEmptyExtractor,
        RelayConfig::default(),
        Some(test_db.db().clone()),
    )
}

/// Registers `name` and returns (session token, the user row).
async fn account(test_db: &TestDb, name: &str) -> (String, db::User) {
    let token = register(db_app(test_db), name).await;
    let user = test_db
        .db()
        .user_by_username(name)
        .await
        .expect("lookup")
        .expect("the registered user exists");
    (token, user)
}

/// Follows one Twitch channel (login `login`) as `user`.
async fn follow_twitch(test_db: &TestDb, user: &db::User, channel_id: &str, login: &str) {
    test_db
        .db()
        .subscribe_twitch(user.id, channel_id, login, login)
        .await
        .expect("the follow inserts");
}

/// Applies one live round: each entry is one live channel
/// (channel id, login, title, viewers, started ms).
async fn go_live(test_db: &TestDb, statuses: &[(&str, &str, &str, i64, i64)]) {
    let mut fallback = HashMap::new();
    let mut rows = Vec::new();
    for (channel_id, login, title, viewers, started_ms) in statuses {
        fallback.insert(channel_id.to_string(), login.to_string());
        rows.push(TwitchLiveStatus {
            channel_id: channel_id.to_string(),
            live: true,
            title: Some(title.to_string()),
            viewers: Some(*viewers),
            started_ms: Some(*started_ms),
        });
    }
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock after the epoch")
        .as_millis()
        .try_into()
        .expect("clock in i64 range");
    let db: &Db = test_db.db();
    let mut tx = db.pool().begin().await.expect("transaction begins");
    db::twitch_apply_round(&mut tx, &rows, &fallback, now_ms)
        .await
        .expect("the round applies");
    tx.commit().await.expect("the round commits");
}

/// GETs `path` and returns (status, raw body text).
async fn get_text(test_db: &TestDb, path: &str, token: Option<&str>) -> (StatusCode, String) {
    let mut builder = Request::builder().method("GET").uri(path);
    if let Some(token) = token {
        builder = builder.header(axum::http::header::AUTHORIZATION, token);
    }
    let response = db_app(test_db)
        .oneshot(builder.body(Body::empty()).expect("the request builds"))
        .await
        .expect("the request succeeds");
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 16 * 1024 * 1024)
        .await
        .expect("the body reads");
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

/// The `items` array of GET /x/live.
async fn x_live(test_db: &TestDb, token: &str) -> (StatusCode, Vec<Value>) {
    let (status, value) =
        get_json(db_app(test_db), &format!("/x/live?authToken={token}"), None).await;
    (
        status,
        value["items"].as_array().cloned().unwrap_or_default(),
    )
}

#[tokio::test]
#[ignore = "requires test database"]
async fn x_live_requires_a_session() {
    let test_db = TestDb::new().await;
    let (status, _body) = get_json(db_app(&test_db), "/x/live", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "no token is rejected");
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn x_live_lists_the_users_live_channels_by_viewers() {
    let test_db = TestDb::new().await;
    let (token, alice) = account(&test_db, "liver").await;
    follow_twitch(&test_db, &alice, CH1, "smallone").await;
    follow_twitch(&test_db, &alice, CH2, "bigone").await;
    go_live(
        &test_db,
        &[
            (CH1, "smallone", "Small stream", 5, 1_000),
            (CH2, "bigone", "Big stream", 100, 2_000),
        ],
    )
    .await;

    let (status, items) = x_live(&test_db, &token).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        items,
        vec![
            json!({
                "service": "twitch",
                "id": CH2,
                "login": "bigone",
                "name": "bigone",
                "title": "Big stream",
                "viewers": 100,
                "startedMs": 2_000,
            }),
            json!({
                "service": "twitch",
                "id": CH1,
                "login": "smallone",
                "name": "smallone",
                "title": "Small stream",
                "viewers": 5,
                "startedMs": 1_000,
            }),
        ],
        "busiest stream first, exact body"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn x_live_only_shows_the_users_own_follows() {
    let test_db = TestDb::new().await;
    let (token, _alice) = account(&test_db, "watcher").await;
    let (other_token, bob) = account(&test_db, "streamer").await;
    follow_twitch(&test_db, &bob, CH1, "bobschannel").await;
    go_live(&test_db, &[(CH1, "bobschannel", "Bob live", 7, 1_000)]).await;

    let (status, items) = x_live(&test_db, &token).await;
    assert_eq!(status, StatusCode::OK);
    assert!(items.is_empty(), "alice follows nobody who is live");
    let (status, items) = x_live(&test_db, &other_token).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(items.len(), 1, "bob sees his own follow");
    assert_eq!(items[0]["id"], CH1);
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn x_feed_marks_twitch_items_live_with_viewers() {
    let test_db = TestDb::new().await;
    let (token, alice) = account(&test_db, "feeder").await;
    follow_twitch(&test_db, &alice, CH1, "onair").await;
    seed_youtube_item(&test_db, YT, "ytvid0000000").await;
    go_live(&test_db, &[(CH1, "onair", "On air", 12, 1_000)]).await;

    let (status, value) = get_json(
        db_app(&test_db),
        &format!("/x/feed?authToken={token}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let item = value["items"]
        .as_array()
        .expect("an item list")
        .iter()
        .find(|item| item["channelId"] == CH1)
        .expect("the live item is in the feed");
    assert_eq!(item["id"], "live-1000");
    assert_eq!(item["service"], "twitch");
    assert_eq!(item["kind"], "live");
    assert_eq!(item["live"], true);
    assert_eq!(item["viewers"], 12);
    assert_eq!(item["startedMs"], 1_000);
    test_db.drop_schema().await;
}

/// Inserts one YouTube feed_items row so the Piped feed bodies are non-empty.
async fn seed_youtube_item(test_db: &TestDb, channel_id: &str, video_id: &str) {
    let item = model::streams::StreamItem {
        title: Some(format!("{video_id} title")),
        uploaded: 1_700_000_000_000,
        ..Default::default()
    };
    let payload = serde_json::to_string(&item)
        .expect("the item serializes")
        .replace('\'', "''");
    let sql = format!(
        "INSERT INTO feed_items (service, channel_id, video_id, uploaded_ms, payload) \
         VALUES ('youtube', '{channel_id}', '{video_id}', 1700000000000, '{payload}')"
    );
    sqlx::query(sqlx::AssertSqlSafe(sql))
        .execute(test_db.db().pool())
        .await
        .expect("the item row inserts");
    sqlx::query(sqlx::AssertSqlSafe(
        "INSERT INTO channel_feed_state (service, channel_id, last_refresh_at) \
         VALUES ('youtube', $1, now()) \
         ON CONFLICT (service, channel_id) DO UPDATE SET last_refresh_at = now()",
    ))
    .bind(channel_id)
    .execute(test_db.db().pool())
    .await
    .expect("the refresh state row inserts");
}

#[tokio::test]
#[ignore = "requires test database"]
async fn twitch_stays_out_of_the_piped_feed_and_exports() {
    let test_db = TestDb::new().await;
    let (token, alice) = account(&test_db, "mixedfeed").await;
    follow_twitch(&test_db, &alice, CH1, "onair").await;
    test_db
        .db()
        .subscribe(alice.id, "youtube", YT)
        .await
        .expect("the follow inserts");
    seed_youtube_item(&test_db, YT, "ytvid0000000").await;
    go_live(&test_db, &[(CH1, "onair", "On air", 12, 1_000)]).await;

    // Piped GET /subscriptions lists only the YouTube follows.
    let (status, value) = get_json(
        db_app(&test_db),
        &format!("/subscriptions?authToken={token}"),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let body = value.to_string();
    assert!(
        !body.contains(CH1),
        "the twitch channel is not in /subscriptions"
    );
    assert!(body.contains(YT), "the youtube channel is still there");

    // Piped GET /feed never mentions the twitch item or channel.
    let (status, body) =
        get_text(&test_db, &format!("/feed?authToken={token}"), Some(&token)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        !body.contains(CH1) && !body.contains("live-1000"),
        "/feed is youtube-only: {body}"
    );

    // Same for the RSS feed.
    let (status, body) = get_text(
        &test_db,
        &format!("/feed/rss?authToken={token}"),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        !body.contains(CH1) && !body.contains("live-1000"),
        "the rss feed is youtube-only"
    );

    // And for the subscriptions export.
    let (status, body) = get_text(
        &test_db,
        &format!("/x/export/subscriptions?authToken={token}&format=piped"),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(!body.contains(CH1), "the export is youtube-only");
    assert!(
        body.contains(YT),
        "the export still has the youtube channel"
    );
    test_db.drop_schema().await;
}
