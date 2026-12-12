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
            ..Default::default()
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
    // lib-4 added artwork fields whose preview URLs change with time: each
    // must be present, and the rest of the body still compares exactly.
    let lib4_keys = ["thumbnail", "thumbnails", "avatar", "game", "itemId"];
    let items: Vec<Value> = items
        .into_iter()
        .map(|mut item| {
            let object = item.as_object_mut().expect("an object");
            for key in lib4_keys {
                assert!(object.remove(key).is_some(), "{key} is present");
            }
            item
        })
        .collect();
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

/// Applies one live round for a channel whose answer carried lib-4's
/// display name, avatar and game.
async fn go_live_with_artwork(test_db: &TestDb, channel_id: &str, login: &str, started_ms: i64) {
    let mut fallback = HashMap::new();
    fallback.insert(channel_id.to_string(), login.to_string());
    let rows = vec![TwitchLiveStatus {
        channel_id: channel_id.to_string(),
        live: true,
        title: Some("Painting".to_string()),
        viewers: Some(42),
        started_ms: Some(started_ms),
        name: Some("Display Name".to_string()),
        avatar_url: Some(
            "https://static-cdn.jtvnw.net/jtv_user_pictures/a-300x300.png".to_string(),
        ),
        game: Some("Art".to_string()),
        vod_id: None,
    }];
    let db: &Db = test_db.db();
    let mut tx = db.pool().begin().await.expect("transaction begins");
    db::twitch_apply_round(&mut tx, &rows, &fallback, started_ms)
        .await
        .expect("the round applies");
    tx.commit().await.expect("the round commits");
}

/// The proxied URL of a Twitch CDN image goes through `/proxy/twitch/`.
fn via_twitch_route(url: &Value) -> bool {
    url.as_str().is_some_and(|url| {
        url.contains("/proxy/twitch/") && url.contains("host=static-cdn.jtvnw.net")
    })
}

#[tokio::test]
#[ignore = "requires test database"]
async fn twitch_items_and_live_entries_carry_artwork() {
    let test_db = TestDb::new().await;
    let (token, alice) = account(&test_db, "artist").await;
    follow_twitch(&test_db, &alice, CH1, "painter").await;
    go_live_with_artwork(&test_db, CH1, "painter", 5_000).await;

    let (status, items) = x_live(&test_db, &token).await;
    assert_eq!(status, StatusCode::OK);
    let entry = &items[0];
    assert_eq!(entry["name"], "Display Name", "{entry}");
    assert_eq!(entry["game"], "Art");
    assert_eq!(entry["itemId"], "live-5000");
    assert!(via_twitch_route(&entry["avatar"]), "{entry}");
    assert!(via_twitch_route(&entry["thumbnail"]), "{entry}");
    assert!(
        entry["thumbnail"]
            .as_str()
            .is_some_and(|url| url.contains("live_user_painter-640x360.jpg")),
        "{entry}"
    );
    assert_eq!(entry["thumbnails"].as_array().map(Vec::len), Some(3));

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
        .cloned()
        .expect("the live item is in the feed");
    assert_eq!(item["id"], entry["itemId"], "the live entry names its item");
    assert_eq!(item["login"], "painter", "{item}");
    assert_eq!(item["game"], "Art");
    assert_eq!(item["uploaderName"], "Display Name");
    assert_eq!(item["uploaderUrl"], "/ui/tw/painter");
    assert!(via_twitch_route(&item["uploaderAvatar"]), "{item}");
    assert!(via_twitch_route(&item["thumbnail"]), "{item}");
    assert_eq!(item["thumbnails"].as_array().map(Vec::len), Some(3));

    // Offline: the broadcast keeps its artwork fields; the thumbnail falls
    // back to the channel avatar.
    let mut tx = test_db
        .db()
        .pool()
        .begin()
        .await
        .expect("transaction begins");
    db::twitch_apply_round(
        &mut tx,
        &[TwitchLiveStatus {
            channel_id: CH1.to_string(),
            live: false,
            ..Default::default()
        }],
        &HashMap::new(),
        9_000,
    )
    .await
    .expect("the round applies");
    tx.commit().await.expect("the round commits");
    let (_status, value) = get_json(
        db_app(&test_db),
        &format!("/x/feed?authToken={token}"),
        None,
    )
    .await;
    let ended = value["items"]
        .as_array()
        .expect("an item list")
        .iter()
        .find(|item| item["channelId"] == CH1)
        .cloned()
        .expect("the item stays");
    assert_eq!(ended["live"], false);
    assert_eq!(ended["thumbnail"], ended["uploaderAvatar"], "{ended}");
    assert_eq!(ended["thumbnails"], json!([]));
    assert_eq!(ended["uploaderName"], "Display Name");
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn older_twitch_items_use_the_channel_display_data() {
    let test_db = TestDb::new().await;
    let (token, alice) = account(&test_db, "oldtimer").await;
    follow_twitch(&test_db, &alice, CH2, "oldlogin").await;
    // An item as stored before lib-4: only a title.
    sqlx::query(
        "INSERT INTO feed_items (service, channel_id, video_id, uploaded_ms, payload) \
         VALUES ('twitch', $1, 'live-7000', 7000, '{\"type\": \"stream\", \"title\": \"Old\"}')",
    )
    .bind(CH2)
    .execute(test_db.db().pool())
    .await
    .expect("the old item inserts");
    test_db
        .db()
        .upsert_channel_meta(&db::ChannelMetaRow {
            service: "twitch".to_owned(),
            channel_id: CH2.to_owned(),
            name: Some("Old Channel".to_owned()),
            handle: Some("oldlogin".to_owned()),
            avatar_url: Some("https://static-cdn.jtvnw.net/old-300x300.png".to_owned()),
            ..Default::default()
        })
        .await
        .expect("the display data stores");

    let (_status, value) = get_json(
        db_app(&test_db),
        &format!("/x/feed?authToken={token}"),
        None,
    )
    .await;
    let item = value["items"]
        .as_array()
        .expect("an item list")
        .iter()
        .find(|item| item["channelId"] == CH2)
        .cloned()
        .expect("the old item is in the feed");
    assert_eq!(item["login"], "oldlogin", "{item}");
    assert_eq!(item["uploaderName"], "Old Channel");
    assert!(via_twitch_route(&item["thumbnail"]), "{item}");
    test_db.drop_schema().await;
}

/// A `VodInfoSource` with scripted answers per VOD id (lib-5).
struct StubVods(HashMap<String, Result<api::VodItem, ()>>);

impl api::VodInfoSource for StubVods {
    fn vod_info(
        &self,
        vod_id: &str,
    ) -> impl std::future::Future<Output = Result<api::VodItem, api::SourceError>> + Send {
        let answer = match self.0.get(vod_id) {
            Some(Ok(item)) => Ok(item.clone()),
            _ => Err(api::SourceError::NotFound),
        };
        std::future::ready(answer)
    }
}

fn vod(id: &str, thumbnail: &str) -> api::VodItem {
    api::VodItem {
        id: id.to_string(),
        title: Some("Broadcast".to_string()),
        created_at_ms: Some(now_ms() - 3_600_000),
        length_seconds: Some(3_600),
        view_count: Some(10),
        thumbnail: Some(thumbnail.to_string()),
        game: None,
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock after the epoch")
        .as_millis()
        .try_into()
        .expect("clock in i64 range")
}

/// Ends broadcasts: each entry is (channel id, login, started ms, vod id).
async fn broadcast_and_end(test_db: &TestDb, entries: &[(&str, &str, i64, Option<&str>)]) {
    for (channel_id, login, started_ms, vod_id) in entries {
        let mut fallback = HashMap::new();
        fallback.insert(channel_id.to_string(), login.to_string());
        for live in [true, false] {
            let status = TwitchLiveStatus {
                channel_id: channel_id.to_string(),
                live,
                title: live.then(|| "Broadcast".to_string()),
                viewers: live.then_some(5),
                started_ms: live.then_some(*started_ms),
                vod_id: vod_id.filter(|_| live).map(str::to_string),
                ..Default::default()
            };
            let mut tx = test_db
                .db()
                .pool()
                .begin()
                .await
                .expect("transaction begins");
            db::twitch_apply_round(&mut tx, &[status], &fallback, *started_ms)
                .await
                .expect("the round applies");
            tx.commit().await.expect("the round commits");
        }
    }
}

const PROCESSING: &str = "https://vod-secure.twitch.tv/_404/404_processing_{width}x{height}.png";
const TEMPLATE: &str = "https://static-cdn.jtvnw.net/cf_vods/abc/thumb/thumb0-{width}x{height}.jpg";

#[tokio::test]
#[ignore = "requires test database"]
async fn finished_broadcasts_become_vods_or_ended() {
    let test_db = TestDb::new().await;
    let (token, alice) = account(&test_db, "rewatcher").await;
    follow_twitch(&test_db, &alice, CH1, "savedone").await;
    follow_twitch(&test_db, &alice, CH2, "goneone").await;
    broadcast_and_end(
        &test_db,
        &[
            (CH1, "savedone", 10_000, Some("900")),
            (CH2, "goneone", 20_000, Some("901")),
        ],
    )
    .await;
    // Before any lookup the VOD id alone makes the item playable.
    let (_status, value) = get_json(
        db_app(&test_db),
        &format!("/x/feed?authToken={token}"),
        None,
    )
    .await;
    let kinds: Vec<(Value, Value)> = value["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| (item["vodId"].clone(), item["kind"].clone()))
        .collect();
    assert_eq!(
        kinds,
        [(json!("900"), json!("vod")), (json!("901"), json!("vod"))],
        "{value}"
    );

    // 900 is still processing on the first lookup, then ready; 901 is gone.
    let db = test_db.db();
    let processing = StubVods(HashMap::from([(
        "900".to_string(),
        Ok(vod("900", PROCESSING)),
    )]));
    assert_eq!(
        server::twitch_live_loop::resolve_vods_once(db, &processing).await,
        1
    );
    let ready = StubVods(HashMap::from([(
        "900".to_string(),
        Ok(vod("900", TEMPLATE)),
    )]));
    assert_eq!(
        server::twitch_live_loop::resolve_vods_once(db, &ready).await,
        1
    );
    assert_eq!(
        server::twitch_live_loop::resolve_vods_once(db, &ready).await,
        0,
        "nothing is left to look up"
    );

    let (_status, value) = get_json(
        db_app(&test_db),
        &format!("/x/feed?authToken={token}"),
        None,
    )
    .await;
    let items = value["items"].as_array().expect("items");
    let saved = items
        .iter()
        .find(|item| item["channelId"] == CH1)
        .expect("CH1");
    assert_eq!(saved["kind"], "vod", "{saved}");
    assert_eq!(saved["vodId"], "900");
    assert_eq!(saved["duration"], 3_600);
    assert!(
        saved["expiresAt"].as_i64().is_some_and(|at| at > now_ms()),
        "{saved}"
    );
    assert!(
        saved["thumbnail"]
            .as_str()
            .is_some_and(|url| url.contains("/proxy/twitch/cf_vods/abc/thumb/thumb0-640x360.jpg")),
        "{saved}"
    );
    assert_eq!(saved["thumbnails"].as_array().map(Vec::len), Some(3));
    let gone = items
        .iter()
        .find(|item| item["channelId"] == CH2)
        .expect("CH2");
    assert_eq!(gone["kind"], "ended", "{gone}");
    assert_eq!(gone["thumbnails"], json!([]));
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn feed_items_looks_up_stored_items_by_key() {
    let test_db = TestDb::new().await;
    let (token, alice) = account(&test_db, "looker").await;
    follow_twitch(&test_db, &alice, CH1, "lookedup").await;
    broadcast_and_end(&test_db, &[(CH1, "lookedup", 30_000, None)]).await;
    let (_other_token, bob) = account(&test_db, "otherone").await;
    follow_twitch(&test_db, &bob, CH2, "notyours").await;
    broadcast_and_end(&test_db, &[(CH2, "notyours", 40_000, Some("1"))]).await;

    let ids = format!("twitch:{CH1}:live-30000,twitch:{CH2}:live-40000,youtube:UCx:abcdefghijk");
    let (status, value) = get_json(
        db_app(&test_db),
        &format!("/x/feed/items?ids={ids}&authToken={token}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{value}");
    let items = value["items"].as_array().expect("items");
    assert_eq!(items.len(), 1, "{value}");
    assert_eq!(items[0]["id"], "live-30000");
    assert_eq!(items[0]["kind"], "ended", "no VOD was recorded");
    assert_eq!(
        value["missing"],
        json!([
            format!("twitch:{CH2}:live-40000"),
            "youtube:UCx:abcdefghijk"
        ]),
        "another user's channel and unknown items are missing"
    );

    for bad in ["", "twitch:onlytwo", "vimeo:a:b", "twitch::x"] {
        let (status, _value) = get_json(
            db_app(&test_db),
            &format!("/x/feed/items?ids={bad}&authToken={token}"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad:?} is rejected");
    }
    let many: Vec<String> = (0..101).map(|n| format!("twitch:{CH1}:live-{n}")).collect();
    let (status, _value) = get_json(
        db_app(&test_db),
        &format!("/x/feed/items?ids={}&authToken={token}", many.join(",")),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "more than 100 keys");
    let (status, _value) =
        get_json(db_app(&test_db), &format!("/x/feed/items?ids={ids}"), None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "a session is required");
    test_db.drop_schema().await;
}

/// One `/x/live` call with extra query parameters.
async fn x_live_with(test_db: &TestDb, token: &str, query: &str) -> Value {
    let (status, value) = get_json(
        db_app(test_db),
        &format!("/x/live?authToken={token}{query}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{value}");
    value
}

/// Applies one live round with `statuses`.
async fn apply(test_db: &TestDb, statuses: &[TwitchLiveStatus], logins: &[(&str, &str)]) {
    let fallback: HashMap<String, String> = logins
        .iter()
        .map(|(id, login)| (id.to_string(), login.to_string()))
        .collect();
    let mut tx = test_db
        .db()
        .pool()
        .begin()
        .await
        .expect("transaction begins");
    db::twitch_apply_round(&mut tx, statuses, &fallback, 50_000)
        .await
        .expect("the round applies");
    tx.commit().await.expect("the round commits");
}

fn on_air(channel_id: &str, started_ms: i64, viewers: i64) -> TwitchLiveStatus {
    TwitchLiveStatus {
        channel_id: channel_id.to_string(),
        live: true,
        title: Some("On air".to_string()),
        viewers: Some(viewers),
        started_ms: Some(started_ms),
        ..Default::default()
    }
}

/// The /x/live long-poll: a version that ignores viewer counts, an
/// immediate answer for a stale `since`, the full wait for an unchanged
/// one, and an early answer when a channel goes live while waiting.
#[tokio::test]
#[ignore = "requires test database"]
async fn x_live_long_poll_waits_for_a_change() {
    let test_db = TestDb::new().await;
    let (token, alice) = account(&test_db, "poller").await;
    follow_twitch(&test_db, &alice, CH1, "firstone").await;
    follow_twitch(&test_db, &alice, CH2, "secondone").await;
    apply(&test_db, &[on_air(CH1, 1_000, 10)], &[(CH1, "firstone")]).await;

    let first = x_live_with(&test_db, &token, "").await;
    let version = first["version"].as_str().expect("a version").to_string();
    apply(&test_db, &[on_air(CH1, 1_000, 999)], &[(CH1, "firstone")]).await;
    let busier = x_live_with(&test_db, &token, "").await;
    assert_eq!(
        busier["version"],
        version.as_str(),
        "viewer counts don't change it"
    );

    let started = std::time::Instant::now();
    let stale = x_live_with(&test_db, &token, "&since=stale&wait=30").await;
    assert_eq!(stale["version"], version.as_str());
    assert!(
        started.elapsed().as_secs() < 5,
        "a stale version answers at once"
    );

    let started = std::time::Instant::now();
    let unchanged = x_live_with(&test_db, &token, &format!("&since={version}&wait=1")).await;
    assert_eq!(unchanged["version"], version.as_str());
    assert!(
        started.elapsed().as_millis() >= 900,
        "an unchanged list waits for the full wait"
    );

    let writer = {
        let pool = test_db.db().pool().clone();
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
            let mut fallback = HashMap::new();
            fallback.insert(CH2.to_string(), "secondone".to_string());
            let mut tx = pool.begin().await.expect("transaction begins");
            db::twitch_apply_round(&mut tx, &[on_air(CH2, 2_000, 5)], &fallback, 60_000)
                .await
                .expect("the round applies");
            tx.commit().await.expect("the round commits");
            api::notify_live_changed();
        })
    };
    let started = std::time::Instant::now();
    let changed = x_live_with(&test_db, &token, &format!("&since={version}&wait=30")).await;
    writer.await.expect("the writer finishes");
    assert!(
        started.elapsed().as_secs() < 10,
        "the change ends the wait early"
    );
    assert_ne!(changed["version"], version.as_str());
    assert_eq!(
        changed["items"].as_array().map(Vec::len),
        Some(2),
        "{changed}"
    );
    test_db.drop_schema().await;
}
