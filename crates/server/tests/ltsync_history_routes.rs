//! Integration tests for the v1 watch-history routes: upsert, metadata
//! patch, single get, the paged list and the two deletes. They share the
//! watch rows of the Piped /x/history routes.
//!
//! The disabled-without-database test always runs; the routes that need the
//! test database are marked ignored.

mod common;

use axum::http::StatusCode;
use common::accounts::{
    NOT_ENABLED, app, delete_text, get_json, get_text, patch_text, post, put, put_text,
    registration_app,
};
use db::TestDb;
use serde_json::{Value, json};
use server::server_config::ServerConfig;

/// Fake channel id: "UC" plus 22 characters, 24 in total.
const CHANNEL: &str = "UCabcdefghijklmnopqrstuv";
const VIDEO_A: &str = "aBcDeFgHiJk";
const VIDEO_B: &str = "kLmNoPqRsTu";
const VIDEO_C: &str = "vWxYzAbCdEf";

/// The JWT of a successful register response.
fn jwt(value: &Value) -> String {
    value["jwt"].as_str().expect("a jwt is returned").to_owned()
}

/// Registers a new account on a /v1 route and returns its JWT.
async fn v1_register(router: axum::Router, name: &str) -> String {
    let body = json!({"name": name, "password": "correct horse battery"}).to_string();
    let (status, value) = post(router, "/v1/account/register", &body, None).await;
    assert_eq!(status, StatusCode::OK, "register succeeds");
    jwt(&value)
}

/// A v1 video with the given id and the fixed metadata of the tests.
fn video(id: &str) -> Value {
    json!({
        "id": id,
        "title": format!("Title of {id}"),
        "thumbnail_url": format!("https://fake/thumb/{id}"),
        "duration": -1,
        "upload_date": 0,
        "uploader": {
            "id": CHANNEL,
            "name": "Uploader",
            "avatar": "https://fake/avatar",
            "verified": true
        }
    })
}

/// A valid v1 entry for `id` with the given added date and state.
fn entry(id: &str, added: i64, state: &str) -> String {
    json!({
        "metadata": {"added_date": added, "watched_state": state, "position_millis": 1000},
        "video": video(id)
    })
    .to_string()
}

/// The JSON object keys of the value, sorted for comparison.
fn keys(value: &Value) -> Vec<&str> {
    let mut keys = value
        .as_object()
        .expect("an object is returned")
        .keys()
        .map(String::as_str)
        .collect::<Vec<_>>();
    keys.sort_unstable();
    keys
}

/// The ids of the entries of a v1 list response.
fn ids(value: &Value) -> Vec<&str> {
    let entries = value.as_array().expect("an array is returned");
    entries
        .iter()
        .filter_map(|entry| entry["video"]["id"].as_str())
        .collect()
}

#[tokio::test]
async fn ltsync_history_routes_are_disabled_without_database() {
    let (status, text, content_type) = get_text(
        app(&ServerConfig::default(), None),
        "/v1/watch_history",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "the list is 404");
    assert_eq!(text, NOT_ENABLED, "the list is the plain-text notice");
    assert!(
        content_type.is_some_and(|value| value.starts_with("text/plain")),
        "the list is plain text"
    );
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ltsync_history_put_get_round_trip() {
    let test_db = TestDb::new().await;
    let token = v1_register(registration_app(&test_db), "synca").await;

    let body = entry(VIDEO_A, 1234, "watching");
    let (status, value) = put(
        registration_app(&test_db),
        "/v1/watch_history/",
        &body,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the upsert succeeds");
    assert_eq!(keys(&value), ["metadata", "video"]);
    assert_eq!(
        keys(&value["metadata"]),
        ["added_date", "position_millis", "watched_state"]
    );
    assert_eq!(value["metadata"]["added_date"], 1234);
    assert_eq!(value["metadata"]["watched_state"], "watching");
    assert_eq!(value["metadata"]["position_millis"], 1000);
    assert_eq!(
        keys(&value["video"]),
        [
            "duration",
            "id",
            "thumbnail_url",
            "title",
            "upload_date",
            "uploader"
        ]
    );
    assert_eq!(
        keys(&value["video"]["uploader"]),
        ["avatar", "id", "name", "verified"]
    );

    let (status, value) = get_json(
        registration_app(&test_db),
        &format!("/v1/watch_history/{VIDEO_A}"),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the single get succeeds");
    assert_eq!(
        value,
        serde_json::from_str::<Value>(&body).unwrap(),
        "the entry round-trips"
    );

    let (status, value) = get_json(
        registration_app(&test_db),
        &format!("/v1/watch_history/{VIDEO_A}/"),
        Some(&token),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "the single get with a slash succeeds"
    );
    assert_eq!(value["video"]["id"], VIDEO_A);

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ltsync_history_put_upserts_by_video_id() {
    let test_db = TestDb::new().await;
    let token = v1_register(registration_app(&test_db), "syncb").await;

    let (status, _) = put(
        registration_app(&test_db),
        "/v1/watch_history/",
        &entry(VIDEO_A, 100, "watching"),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the first upsert succeeds");

    let mut updated = json!({
        "metadata": {"added_date": 200, "watched_state": "completed", "position_millis": null},
        "video": video(VIDEO_A)
    });
    updated["video"]["title"] = json!("Second title");
    let (status, value) = put(
        registration_app(&test_db),
        "/v1/watch_history/",
        &updated.to_string(),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the second upsert succeeds");
    assert_eq!(value["video"]["title"], "Second title");

    let (status, value) = get_json(
        registration_app(&test_db),
        "/v1/watch_history/",
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the list succeeds");
    assert_eq!(ids(&value), [VIDEO_A], "the upsert replaces, not adds");

    let (status, value) = get_json(
        registration_app(&test_db),
        &format!("/v1/watch_history/{VIDEO_A}"),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the single get succeeds");
    assert_eq!(
        value["video"]["title"], "Second title",
        "the metadata is replaced"
    );
    assert_eq!(value["metadata"]["watched_state"], "completed");
    assert_eq!(value["metadata"]["added_date"], 200);
    assert!(
        value["metadata"]["position_millis"].is_null(),
        "a missing position is null"
    );

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ltsync_history_patch_updates_metadata_only() {
    let test_db = TestDb::new().await;
    let token = v1_register(registration_app(&test_db), "syncc").await;

    let (status, _) = put(
        registration_app(&test_db),
        "/v1/watch_history/",
        &entry(VIDEO_A, 500, "watching"),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the upsert succeeds");

    let body = json!({"added_date": 700, "watched_state": "completed", "position_millis": null})
        .to_string();
    let (status, text, _) = patch_text(
        registration_app(&test_db),
        &format!("/v1/watch_history/{VIDEO_A}"),
        &body,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the patch succeeds");
    assert_eq!(text, "", "the success body is empty");

    let (status, value) = get_json(
        registration_app(&test_db),
        &format!("/v1/watch_history/{VIDEO_A}"),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the single get succeeds");
    assert_eq!(value["metadata"]["added_date"], 700, "the added date moved");
    assert_eq!(value["metadata"]["watched_state"], "completed");
    assert!(
        value["metadata"]["position_millis"].is_null(),
        "the position was cleared"
    );
    assert_eq!(
        value["video"]["title"],
        format!("Title of {VIDEO_A}"),
        "the video is untouched"
    );

    let body =
        json!({"added_date": 800, "watched_state": "watching", "position_millis": 10}).to_string();
    let (status, text, content_type) = patch_text(
        registration_app(&test_db),
        &format!("/v1/watch_history/{VIDEO_C}"),
        &body,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "a missing entry is 404");
    assert_eq!(text, "Video not found.");
    assert!(
        content_type.is_some_and(|value| value.starts_with("text/plain")),
        "the failure is plain text"
    );

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ltsync_history_list_paging_and_order() {
    let test_db = TestDb::new().await;
    let token = v1_register(registration_app(&test_db), "syncd").await;

    for (id, added) in [(VIDEO_A, 100i64), (VIDEO_B, 300), (VIDEO_C, 200)] {
        let (status, _) = put(
            registration_app(&test_db),
            "/v1/watch_history",
            &entry(id, added, "watching"),
            Some(&token),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "the upsert succeeds");
    }

    let (status, value) = get_json(
        registration_app(&test_db),
        "/v1/watch_history",
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the list succeeds");
    assert_eq!(
        ids(&value),
        [VIDEO_B, VIDEO_C, VIDEO_A],
        "the newest comes first"
    );

    let (status, value) = get_json(
        registration_app(&test_db),
        "/v1/watch_history/?page=1&page_size=2",
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the first page succeeds");
    assert_eq!(
        ids(&value),
        [VIDEO_B, VIDEO_C],
        "the first page holds the newest two"
    );

    let (status, value) = get_json(
        registration_app(&test_db),
        "/v1/watch_history/?page=2&page_size=2",
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the second page succeeds");
    assert_eq!(ids(&value), [VIDEO_A], "the second page holds the oldest");

    let (status, value) = get_json(
        registration_app(&test_db),
        "/v1/watch_history/?page=0&page_size=2",
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "page zero succeeds");
    assert_eq!(
        ids(&value),
        [VIDEO_B, VIDEO_C],
        "page zero acts as page one"
    );

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ltsync_history_state_filter() {
    let test_db = TestDb::new().await;
    let token = v1_register(registration_app(&test_db), "synce").await;

    for (id, state) in [
        (VIDEO_A, "watching"),
        (VIDEO_B, "completed"),
        (VIDEO_C, "watching"),
    ] {
        let (status, _) = put(
            registration_app(&test_db),
            "/v1/watch_history",
            &entry(id, 100, state),
            Some(&token),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "the upsert succeeds");
    }

    let (status, value) = get_json(
        registration_app(&test_db),
        "/v1/watch_history?state=completed",
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the filtered list succeeds");
    assert_eq!(ids(&value), [VIDEO_B], "only the completed entry is listed");

    let (status, text, content_type) = get_text(
        registration_app(&test_db),
        "/v1/watch_history?state=bogus",
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "a bogus state is 400");
    assert_eq!(text, "Invalid request sent.");
    assert!(
        content_type.is_some_and(|value| value.starts_with("text/plain")),
        "the failure is plain text"
    );

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ltsync_history_get_absent_404() {
    let test_db = TestDb::new().await;
    let token = v1_register(registration_app(&test_db), "syncf").await;

    let (status, text, content_type) = get_text(
        registration_app(&test_db),
        &format!("/v1/watch_history/{VIDEO_A}"),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "a missing entry is 404");
    assert_eq!(text, "Video not found.");
    assert!(
        content_type.is_some_and(|value| value.starts_with("text/plain")),
        "the failure is plain text"
    );

    let (status, value) = get_json(
        registration_app(&test_db),
        "/v1/watch_history/",
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the list succeeds");
    assert!(
        value.as_array().expect("an array is returned").is_empty(),
        "the user owns no entry"
    );

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ltsync_history_delete_one_and_clear() {
    let test_db = TestDb::new().await;
    let token = v1_register(registration_app(&test_db), "syncg").await;

    for id in [VIDEO_A, VIDEO_B] {
        let (status, _) = put(
            registration_app(&test_db),
            "/v1/watch_history",
            &entry(id, 100, "watching"),
            Some(&token),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "the upsert succeeds");
    }

    let (status, text, _) = delete_text(
        registration_app(&test_db),
        &format!("/v1/watch_history/{VIDEO_A}"),
        "",
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the single delete succeeds");
    assert_eq!(text, "", "the success body is empty");

    let (status, text, content_type) = get_text(
        registration_app(&test_db),
        &format!("/v1/watch_history/{VIDEO_A}"),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "the entry is gone");
    assert_eq!(text, "Video not found.");
    assert!(
        content_type.is_some_and(|value| value.starts_with("text/plain")),
        "the failure is plain text"
    );

    let (status, _text, _) = delete_text(
        registration_app(&test_db),
        &format!("/v1/watch_history/{VIDEO_C}"),
        "",
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "a missing id still is 200");

    let (status, text, _) = delete_text(
        registration_app(&test_db),
        "/v1/watch_history/",
        "",
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the clear succeeds");
    assert_eq!(text, "", "the success body is empty");

    let (status, value) = get_json(
        registration_app(&test_db),
        "/v1/watch_history",
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the list succeeds");
    assert!(
        value.as_array().expect("an array is returned").is_empty(),
        "all the entries are gone"
    );

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ltsync_history_put_respects_history_enabled() {
    let test_db = TestDb::new().await;
    let token = v1_register(registration_app(&test_db), "synch").await;

    let (status, _value) = put(
        registration_app(&test_db),
        "/x/history/settings",
        r#"{"enabled": false}"#,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the setting switch succeeds");

    let (status, value) = put(
        registration_app(&test_db),
        "/v1/watch_history/",
        &entry(VIDEO_A, 100, "watching"),
        Some(&token),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "the upsert answers 200 with the body"
    );
    assert_eq!(value["video"]["id"], VIDEO_A);

    let (status, text, _) = get_text(
        registration_app(&test_db),
        &format!("/v1/watch_history/{VIDEO_A}"),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "the entry was not stored");
    assert_eq!(text, "Video not found.");

    let (status, _value) = put(
        registration_app(&test_db),
        "/x/history/settings",
        r#"{"enabled": true}"#,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the re-enable succeeds");

    let (status, _) = put(
        registration_app(&test_db),
        "/v1/watch_history/",
        &entry(VIDEO_A, 100, "watching"),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the upsert succeeds");

    let (status, value) = get_json(
        registration_app(&test_db),
        &format!("/v1/watch_history/{VIDEO_A}"),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the entry is stored again");
    assert_eq!(value["video"]["id"], VIDEO_A);

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ltsync_history_shares_data_with_piped() {
    let test_db = TestDb::new().await;
    let token = v1_register(registration_app(&test_db), "synci").await;

    let (status, _) = put(
        registration_app(&test_db),
        "/v1/watch_history/",
        &entry(VIDEO_A, 100, "watching"),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the v1 upsert succeeds");

    let (status, value) = get_json(registration_app(&test_db), "/x/history", Some(&token)).await;
    assert_eq!(status, StatusCode::OK, "the Piped list succeeds");
    let items = value["items"].as_array().expect("an items array");
    let url = format!("/watch?v={VIDEO_A}");
    assert!(
        items.iter().any(|item| item["url"].as_str() == Some(&url)),
        "the v1 entry is visible to Piped"
    );

    let body = json!({"videoId": VIDEO_B, "position": 30, "duration": 600}).to_string();
    let (status, _value) = post(
        registration_app(&test_db),
        "/x/history",
        &body,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the Piped post succeeds");

    let (status, value) = get_json(
        registration_app(&test_db),
        "/v1/watch_history/",
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the v1 list succeeds");
    let entry = value
        .as_array()
        .expect("an array is returned")
        .iter()
        .find(|entry| entry["video"]["id"].as_str() == Some(VIDEO_B))
        .expect("the Piped entry is visible");
    assert_eq!(
        entry["metadata"]["watched_state"], "watching",
        "a Piped entry is watching"
    );

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ltsync_history_validation() {
    let test_db = TestDb::new().await;
    let token = v1_register(registration_app(&test_db), "syncj").await;

    let cases: [(&str, &str); 6] = [
        (
            "a bad state is 400",
            r#"{"metadata": {"added_date": 1, "watched_state": "bogus", "position_millis": null}, "video": {"id": "aBcDeFgHiJk", "title": "t", "thumbnail_url": "", "duration": -1, "upload_date": 0, "uploader": {"id": "UCabcdefghijklmnopqrstuv", "name": "U", "avatar": null, "verified": false}}}"#,
        ),
        (
            "a negative added date is 400",
            r#"{"metadata": {"added_date": -1, "watched_state": "watching", "position_millis": null}, "video": {"id": "aBcDeFgHiJk", "title": "t", "thumbnail_url": "", "duration": -1, "upload_date": 0, "uploader": {"id": "UCabcdefghijklmnopqrstuv", "name": "U", "avatar": null, "verified": false}}}"#,
        ),
        (
            "a negative position is 400",
            r#"{"metadata": {"added_date": 1, "watched_state": "watching", "position_millis": -1}, "video": {"id": "aBcDeFgHiJk", "title": "t", "thumbnail_url": "", "duration": -1, "upload_date": 0, "uploader": {"id": "UCabcdefghijklmnopqrstuv", "name": "U", "avatar": null, "verified": false}}}"#,
        ),
        (
            "a bad video id is 400",
            r#"{"metadata": {"added_date": 1, "watched_state": "watching", "position_millis": null}, "video": {"id": "not a video id", "title": "t", "thumbnail_url": "", "duration": -1, "upload_date": 0, "uploader": {"id": "UCabcdefghijklmnopqrstuv", "name": "U", "avatar": null, "verified": false}}}"#,
        ),
        (
            "a missing metadata is 400",
            r#"{"video": {"id": "aBcDeFgHiJk", "title": "t", "thumbnail_url": "", "duration": -1, "upload_date": 0, "uploader": {"id": "UCabcdefghijklmnopqrstuv", "name": "U", "avatar": null, "verified": false}}}"#,
        ),
        (
            "a missing video is 400",
            r#"{"metadata": {"added_date": 1, "watched_state": "watching", "position_millis": null}}"#,
        ),
    ];
    for (message, body) in cases {
        let (status, text, content_type) = put_text(
            registration_app(&test_db),
            "/v1/watch_history",
            body,
            Some(&token),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{message}");
        assert_eq!(text, "Invalid request sent.", "{message}");
        assert!(
            content_type.is_some_and(|value| value.starts_with("text/plain")),
            "{message} plain text"
        );
    }

    let (status, text, _) = put_text(
        registration_app(&test_db),
        "/v1/watch_history",
        "\"not an object\"",
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "a non-object body is 400");
    assert_eq!(text, "Invalid request sent.");

    let body =
        json!({"added_date": 1, "watched_state": "bogus", "position_millis": null}).to_string();
    let (status, text, _) = patch_text(
        registration_app(&test_db),
        &format!("/v1/watch_history/{VIDEO_A}"),
        &body,
        Some(&token),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "a bad patched state is 400"
    );
    assert_eq!(text, "Invalid request sent.");

    let (status, text, _) = get_text(
        registration_app(&test_db),
        "/v1/watch_history?page=abc",
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "a non-integer page is 400");
    assert!(!text.is_empty(), "the list failure has a body");

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ltsync_history_isolated_between_users() {
    let test_db = TestDb::new().await;
    let alice = v1_register(registration_app(&test_db), "synck").await;
    let bob = v1_register(registration_app(&test_db), "syncm").await;

    let (status, _) = put(
        registration_app(&test_db),
        "/v1/watch_history",
        &entry(VIDEO_A, 100, "watching"),
        Some(&alice),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "alice's upsert succeeds");

    let (status, text, _) = get_text(
        registration_app(&test_db),
        &format!("/v1/watch_history/{VIDEO_A}"),
        Some(&bob),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "bob cannot get alice's entry"
    );
    assert_eq!(text, "Video not found.");

    let body =
        json!({"added_date": 1, "watched_state": "watching", "position_millis": null}).to_string();
    let (status, text, _) = patch_text(
        registration_app(&test_db),
        &format!("/v1/watch_history/{VIDEO_A}"),
        &body,
        Some(&bob),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "bob cannot patch alice's entry"
    );
    assert_eq!(text, "Video not found.");

    let (status, _, _) = delete_text(
        registration_app(&test_db),
        &format!("/v1/watch_history/{VIDEO_A}"),
        "",
        Some(&bob),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "bob's delete still is 200");

    let (status, value) =
        get_json(registration_app(&test_db), "/v1/watch_history/", Some(&bob)).await;
    assert_eq!(status, StatusCode::OK, "bob's list succeeds");
    assert!(
        value.as_array().expect("an array is returned").is_empty(),
        "bob owns no entry"
    );

    let (status, value) = get_json(
        registration_app(&test_db),
        "/v1/watch_history",
        Some(&alice),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "alice's list succeeds");
    assert_eq!(ids(&value), [VIDEO_A], "alice's entry is untouched");

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ltsync_history_require_token() {
    let test_db = TestDb::new().await;

    let (status, text, content_type) =
        get_text(registration_app(&test_db), "/v1/watch_history/", None).await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "the list without a token is 401"
    );
    assert!(!text.is_empty(), "the list without a token has a body");
    assert!(
        content_type.is_some_and(|value| value.starts_with("text/plain")),
        "the list is plain text"
    );

    let (status, _, _) = get_text(
        registration_app(&test_db),
        "/v1/watch_history/",
        Some("not a real jwt"),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "the list with a bogus token is 401"
    );

    let (status, _text, content_type) = put_text(
        registration_app(&test_db),
        "/v1/watch_history",
        &entry(VIDEO_A, 100, "watching"),
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "the upsert without a token is 401"
    );
    assert!(
        content_type.is_some_and(|value| value.starts_with("text/plain")),
        "the upsert is plain text"
    );

    let (status, _, _) = put_text(
        registration_app(&test_db),
        "/v1/watch_history",
        &entry(VIDEO_A, 100, "watching"),
        Some("not a real jwt"),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "the upsert with a bogus token is 401"
    );

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ltsync_history_reject_overlong_video_fields() {
    let test_db = TestDb::new().await;
    let token = v1_register(registration_app(&test_db), "synchover").await;

    let body = |video: Value| {
        json!({
            "metadata": {"added_date": 1, "watched_state": "watching", "position_millis": 1000},
            "video": video
        })
        .to_string()
    };

    let mut over_title = video(VIDEO_A);
    over_title["title"] = Value::String("t".repeat(1001));
    let mut over_thumb = video(VIDEO_A);
    over_thumb["thumbnail_url"] = Value::String("x".repeat(2049));
    let mut over_name = video(VIDEO_A);
    over_name["uploader"]["name"] = Value::String("n".repeat(201));
    for (mutated, what) in [
        (over_title, "an over-long title"),
        (over_thumb, "an over-long thumbnail"),
        (over_name, "an over-long uploader name"),
    ] {
        let (status, text, _) = put_text(
            registration_app(&test_db),
            "/v1/watch_history/",
            &body(mutated),
            Some(&token),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{what} is 400");
        assert_eq!(text, "Invalid request sent.");
    }

    let mut at_limit = video(VIDEO_A);
    at_limit["title"] = Value::String("t".repeat(1000));
    at_limit["thumbnail_url"] = Value::String("x".repeat(2048));
    at_limit["uploader"]["name"] = Value::String("n".repeat(200));
    at_limit["uploader"]["id"] = Value::String(format!("UC{}", "c".repeat(62)));
    let (status, value) = put(
        registration_app(&test_db),
        "/v1/watch_history/",
        &body(at_limit),
        Some(&token),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "values exactly at the limit are accepted"
    );
    assert_eq!(
        value["video"]["id"], VIDEO_A,
        "the at-limit video is stored"
    );

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ltsync_history_huge_page_returns_empty_list() {
    let test_db = TestDb::new().await;
    let token = v1_register(registration_app(&test_db), "synchp").await;

    let (status, value) = get_json(
        registration_app(&test_db),
        "/v1/watch_history/?page=9223372036854775807",
        Some(&token),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "a page beyond the i64 range still succeeds"
    );
    assert!(
        value.as_array().is_some_and(|entries| entries.is_empty()),
        "the huge page holds no entries"
    );

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ltsync_history_rejects_out_of_range_added_date() {
    let test_db = TestDb::new().await;
    let token = v1_register(registration_app(&test_db), "synchd").await;

    let (status, text, _) = put_text(
        registration_app(&test_db),
        "/v1/watch_history/",
        &entry(VIDEO_A, i64::MAX, "watching"),
        Some(&token),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "a too-large added_date is 400 on the upsert"
    );
    assert_eq!(
        text, "Invalid request sent.",
        "the upsert failure has the same body"
    );

    let (status, value) = put(
        registration_app(&test_db),
        "/v1/watch_history/",
        &entry(VIDEO_A, 253_402_300_799_000, "watching"),
        Some(&token),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "the maximum instant is accepted on the upsert"
    );
    assert_eq!(
        value["metadata"]["added_date"], 253_402_300_799_000i64,
        "the maximum instant round-trips"
    );

    let patch =
        json!({"added_date": i64::MAX, "watched_state": "watching", "position_millis": 1000})
            .to_string();
    let (status, text, _) = patch_text(
        registration_app(&test_db),
        &format!("/v1/watch_history/{VIDEO_A}/"),
        &patch,
        Some(&token),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "a too-large added_date is 400 on the patch"
    );
    assert_eq!(
        text, "Invalid request sent.",
        "the patch failure has the same body"
    );

    let (status, value) = get_json(
        registration_app(&test_db),
        &format!("/v1/watch_history/{VIDEO_A}/"),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the stored entry still exists");
    assert_eq!(
        value["metadata"]["added_date"], 253_402_300_799_000i64,
        "the stored entry is unchanged by the rejected patch"
    );

    test_db.drop_schema().await;
}
