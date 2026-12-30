//! GET /config route tests for the additive `extensions` list.

mod common;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use common::accounts::app;
use common::accounts::get_json;
use db::TestDb;
use server::server_config::ServerConfig;
use tower::ServiceExt;

/// The exact extension names of the no-database app (RYD on by default).
const NO_DB_NAMES: &[&str] = &[
    "audio-download",
    "chat",
    "dash-manifest",
    "hls",
    "music-search",
    "ryd",
    "sabr-hold",
    "sponsorblock-relay",
    "streamsDetail",
    "transcript",
    "twitchVods",
    "video-download",
    "watch-reports",
    "web-ui",
    "youtube-chat",
    "youtube-urls",
];

/// The exact extension names of the database app.
const WITH_DB_NAMES: &[&str] = &[
    "apiKeys",
    "app-v1",
    "audio-download",
    "channelMeta",
    "chat",
    "dash-manifest",
    "feed",
    "feed-token",
    "history",
    "hls",
    "itemFlags",
    "live",
    "liveLongPoll",
    "ltsync-v1",
    "music-search",
    "playlist-prefs",
    "preferences",
    "ryd",
    "sabr-hold",
    "sponsorblock-relay",
    "streamsDetail",
    "subscriptions",
    "subscriptions-io",
    "transcript",
    "twitchArtwork",
    "twitchVods",
    "video-download",
    "watch-reports",
    "web-ui",
    "youtube-chat",
    "youtube-urls",
    "youtubeLive",
];

fn extensions_of(value: &serde_json::Value) -> Vec<String> {
    value["extensions"]
        .as_array()
        .expect("the extensions key is a JSON array")
        .iter()
        .map(|name| name.as_str().expect("names are strings").to_string())
        .collect()
}

#[tokio::test]
async fn config_lists_extensions_without_database() {
    let router = app(&ServerConfig::default(), None);
    let (status, value) = get_json(router, "/config", None).await;
    assert_eq!(status, StatusCode::OK, "/config returns 200");
    assert_eq!(
        extensions_of(&value),
        NO_DB_NAMES,
        "without a database the database-backed groups are omitted"
    );
}

#[tokio::test]
#[ignore = "requires test database"]
async fn config_lists_extensions_with_database() {
    let test_db = TestDb::new().await;
    let router = app(&ServerConfig::default(), Some(test_db.db().clone()));
    let (status, value) = get_json(router, "/config", None).await;
    assert_eq!(status, StatusCode::OK, "/config returns 200");
    assert_eq!(
        extensions_of(&value),
        WITH_DB_NAMES,
        "with a database the database-backed groups are advertised"
    );
}

#[tokio::test]
async fn config_existing_fields_unchanged() {
    let (status, value) = get_json(app(&ServerConfig::default(), None), "/config", None).await;
    assert_eq!(status, StatusCode::OK, "/config returns 200");
    assert_eq!(
        value.get("donationUrl"),
        Some(&serde_json::Value::Null),
        "donationUrl stays null"
    );
    assert_eq!(
        value.get("statusPageUrl"),
        Some(&serde_json::Value::Null),
        "statusPageUrl stays null"
    );
    assert_eq!(
        value.get("imageProxyUrl"),
        Some(&serde_json::Value::String(
            "http://127.0.0.1:8080/proxy".to_string()
        )),
        "imageProxyUrl is the default public URL's proxy base"
    );
    assert_eq!(
        value.get("s3Enabled"),
        Some(&serde_json::Value::Bool(false)),
        "s3Enabled stays false"
    );
    assert_eq!(
        value.get("registrationDisabled"),
        Some(&serde_json::Value::Bool(true)),
        "registrationDisabled stays true"
    );
    assert_eq!(
        value.get("countries"),
        Some(&serde_json::Value::Null),
        "countries stays null"
    );
    assert!(
        value.get("extensions").is_some(),
        "extensions is the only new key"
    );
    let raw = raw_config_body(app(&ServerConfig::default(), None)).await;
    let tail = raw
        .split_once("\"extensions\":")
        .expect("extensions is a key of the raw body");
    let after_key = tail.1;
    assert!(
        after_key.starts_with('['),
        "extensions maps to a JSON array: {raw}"
    );
    assert!(
        !after_key[1..].contains(':'),
        "extensions is the last key in the /config body: {raw}"
    );
}

/// The raw `/config` body (key order is not preserved by serde_json::Value).
async fn raw_config_body(router: Router) -> String {
    let request = Request::builder()
        .uri("/config")
        .body(Body::empty())
        .expect("the request builds");
    let response = router.oneshot(request).await.expect("the request succeeds");
    let bytes = to_bytes(response.into_body(), 4096)
        .await
        .expect("the body reads");
    String::from_utf8(bytes.to_vec()).expect("the body is UTF-8")
}
