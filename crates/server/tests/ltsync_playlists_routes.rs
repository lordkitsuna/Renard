//! Integration tests for the v1 playlist routes: list/create, single
//! get/update/delete and the videos append/remove. They share the playlist
//! rows of the Piped /user/playlists routes.
//!
//! The disabled-without-database test always runs; the routes that need the
//! test database are marked ignored.

mod common;

use axum::http::StatusCode;
use common::accounts::{
    NOT_ENABLED, app, delete_text, get_json, get_text, patch, patch_text, post, post_text,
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
const MISSING_ID: &str = "f0e1d2c3-b4a5-9687-8899-aabbccddeeff";
/// The playlist video limit of the api crate.
const MAX_VIDEOS: usize = 5000;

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

#[tokio::test]
async fn ltsync_playlist_routes_are_disabled_without_database() {
    let (status, text, content_type) =
        get_text(app(&ServerConfig::default(), None), "/v1/playlists/", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "the list is 404");
    assert_eq!(text, NOT_ENABLED, "the list is the plain-text notice");
    assert!(
        content_type.is_some_and(|value| value.starts_with("text/plain")),
        "the list is plain text"
    );
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ltsync_playlists_create_list_both_slash_forms() {
    let test_db = TestDb::new().await;
    let token = v1_register(registration_app(&test_db), "syncmix").await;

    let body = json!({"title": "First", "description": "A note"}).to_string();
    let (status, value) = post(
        registration_app(&test_db),
        "/v1/playlists",
        &body,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "create succeeds");
    assert_eq!(
        keys(&value),
        ["description", "id", "thumbnail_url", "title", "video_count"]
    );
    let first = value["id"].as_str().expect("the id is a string").to_owned();
    assert_ne!(first, MISSING_ID, "a real id is returned");
    assert_eq!(value["title"], "First");
    assert_eq!(value["description"], "A note");
    assert!(value["thumbnail_url"].is_null(), "no thumbnail yet");
    assert_eq!(value["video_count"], 0);

    let body = json!({"title": "Second"}).to_string();
    let (status, value) = post(
        registration_app(&test_db),
        "/v1/playlists/",
        &body,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "create with a slash succeeds");
    let second = value["id"].as_str().expect("the id is a string").to_owned();
    assert_ne!(second, first, "the ids differ");
    assert_eq!(value["description"], "", "a missing description is empty");

    for path in ["/v1/playlists", "/v1/playlists/"] {
        let (status, value) = get_json(registration_app(&test_db), path, Some(&token)).await;
        assert_eq!(status, StatusCode::OK, "{path} lists");
        let playlists = value.as_array().expect("an array is returned");
        assert_eq!(playlists.len(), 2, "{path} lists both playlists");
        for playlist in playlists {
            assert_eq!(
                keys(playlist),
                ["description", "id", "thumbnail_url", "title", "video_count"]
            );
        }
        let ids: Vec<&str> = playlists.iter().filter_map(|p| p["id"].as_str()).collect();
        assert!(
            ids.contains(&first.as_str()) && ids.contains(&second.as_str()),
            "{path} lists both ids"
        );
    }

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ltsync_playlists_get_one_shape() {
    let test_db = TestDb::new().await;
    let token = v1_register(registration_app(&test_db), "syncshape").await;

    let body = json!({"title": "One"}).to_string();
    let (status, value) = post(
        registration_app(&test_db),
        "/v1/playlists",
        &body,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "create succeeds");
    let id = value["id"].as_str().expect("the id is a string").to_owned();

    let round_trip = json!({
        "id": VIDEO_B,
        "title": "Round trip",
        "thumbnail_url": "https://fake/thumb/rt",
        "duration": 123,
        "upload_date": 1735689600,
        "uploader": {
            "id": CHANNEL,
            "name": "Uploader",
            "avatar": null,
            "verified": false
        }
    });
    let body = json!([video(VIDEO_A), round_trip]).to_string();
    let (status, text, _) = post_text(
        registration_app(&test_db),
        &format!("/v1/playlists/{id}/videos"),
        &body,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the append succeeds");
    assert_eq!(text, "", "the success body is empty");

    for path in [
        format!("/v1/playlists/{id}"),
        format!("/v1/playlists/{id}/"),
    ] {
        let (status, value) = get_json(registration_app(&test_db), &path, Some(&token)).await;
        assert_eq!(status, StatusCode::OK, "{path} fetches");
        assert_eq!(keys(&value), ["playlist", "videos"]);
        let playlist = &value["playlist"];
        assert_eq!(
            keys(playlist),
            ["description", "id", "thumbnail_url", "title", "video_count"]
        );
        assert_eq!(playlist["id"], id, "{path}");
        assert_eq!(playlist["title"], "One", "{path}");
        assert_eq!(playlist["video_count"], 2, "{path} counts the videos");
        let videos = value["videos"].as_array().expect("a videos array");
        assert_eq!(videos.len(), 2, "{path} lists both videos");
        assert_eq!(videos[0]["id"], VIDEO_A, "{path} keeps the order");
        assert_eq!(videos[1]["id"], VIDEO_B, "{path} keeps the order");
        for video in videos {
            assert_eq!(
                keys(video),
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
                keys(&video["uploader"]),
                ["avatar", "id", "name", "verified"]
            );
        }
        assert_eq!(videos[0]["title"], format!("Title of {VIDEO_A}"));
        assert_eq!(
            videos[0]["duration"], -1,
            "{path} a negative duration is -1"
        );
        assert_eq!(videos[0]["upload_date"], 0);
        assert_eq!(videos[0]["uploader"]["avatar"], "https://fake/avatar");
        assert_eq!(videos[0]["uploader"]["verified"], true);
        assert_eq!(videos[1]["title"], "Round trip", "{path}");
        assert_eq!(
            videos[1]["duration"], 123,
            "{path} the duration round-trips"
        );
        assert_eq!(
            videos[1]["upload_date"], 1735689600,
            "{path} the upload date round-trips"
        );
        assert!(videos[1]["uploader"]["avatar"].is_null());
        assert_eq!(videos[1]["uploader"]["verified"], false);
    }

    let (status, text, content_type) = get_text(
        registration_app(&test_db),
        &format!("/v1/playlists/{MISSING_ID}"),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "a missing playlist is 404");
    assert_eq!(text, "Playlist not found.");
    assert!(
        content_type.is_some_and(|value| value.starts_with("text/plain")),
        "the failure is plain text"
    );

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ltsync_playlists_patch() {
    let test_db = TestDb::new().await;
    let token = v1_register(registration_app(&test_db), "syncced").await;

    let body = json!({"title": "First", "description": "Old"}).to_string();
    let (status, value) = post(
        registration_app(&test_db),
        "/v1/playlists",
        &body,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "create succeeds");
    let id = value["id"].as_str().expect("the id is a string").to_owned();

    let body = json!({"title": "Second", "description": "New"}).to_string();
    let (status, value) = patch(
        registration_app(&test_db),
        &format!("/v1/playlists/{id}"),
        &body,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the update succeeds");
    assert_eq!(value["id"], id, "the id is kept");
    assert_eq!(value["title"], "Second");
    assert_eq!(value["description"], "New");
    assert_eq!(value["video_count"], 0);

    let body = json!({"title": "Third"}).to_string();
    let (status, value) = patch(
        registration_app(&test_db),
        &format!("/v1/playlists/{id}/"),
        &body,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the update with a slash succeeds");
    assert_eq!(value["title"], "Third");
    assert_eq!(value["description"], "", "a missing description is cleared");

    let (status, text, content_type) = patch_text(
        registration_app(&test_db),
        &format!("/v1/playlists/{MISSING_ID}"),
        &body,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "a missing playlist is 404");
    assert_eq!(text, "Playlist not found.");
    assert!(
        content_type.is_some_and(|value| value.starts_with("text/plain")),
        "the failure is plain text"
    );

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ltsync_playlists_remove_video_removes_first_occurrence() {
    let test_db = TestDb::new().await;
    let token = v1_register(registration_app(&test_db), "syncrm").await;

    let body = json!({"title": "Dups"}).to_string();
    let (status, value) = post(
        registration_app(&test_db),
        "/v1/playlists",
        &body,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "create succeeds");
    let id = value["id"].as_str().expect("the id is a string").to_owned();

    let body = json!([video(VIDEO_A), video(VIDEO_B), video(VIDEO_A)]).to_string();
    let (status, _, _) = post_text(
        registration_app(&test_db),
        &format!("/v1/playlists/{id}/videos"),
        &body,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the append succeeds");

    let (status, text, _) = delete_text(
        registration_app(&test_db),
        &format!("/v1/playlists/{id}/videos/{VIDEO_A}"),
        "",
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the first occurrence is removed");
    assert_eq!(text, "", "the success body is empty");

    let (_, value) = get_json(
        registration_app(&test_db),
        &format!("/v1/playlists/{id}"),
        Some(&token),
    )
    .await;
    let ids: Vec<&str> = value["videos"]
        .as_array()
        .expect("a videos array")
        .iter()
        .filter_map(|video| video["id"].as_str())
        .collect();
    assert_eq!(ids, [VIDEO_B, VIDEO_A], "only the first occurrence went");

    let (status, _, _) = delete_text(
        registration_app(&test_db),
        &format!("/v1/playlists/{id}/videos/{VIDEO_A}/"),
        "",
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the second occurrence is removed");

    let (status, text, content_type) = delete_text(
        registration_app(&test_db),
        &format!("/v1/playlists/{id}/videos/{VIDEO_C}"),
        "",
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "a missing video is 404");
    assert_eq!(text, "Video not found.");
    assert!(
        content_type.is_some_and(|value| value.starts_with("text/plain")),
        "the failure is plain text"
    );

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ltsync_playlists_delete_then_404() {
    let test_db = TestDb::new().await;
    let token = v1_register(registration_app(&test_db), "syncgone").await;

    let body = json!({"title": "Gone"}).to_string();
    let (status, value) = post(
        registration_app(&test_db),
        "/v1/playlists",
        &body,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "create succeeds");
    let id = value["id"].as_str().expect("the id is a string").to_owned();

    let body = json!([video(VIDEO_A)]).to_string();
    let (status, _, _) = post_text(
        registration_app(&test_db),
        &format!("/v1/playlists/{id}/videos"),
        &body,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the append succeeds");

    let (status, text, _) = delete_text(
        registration_app(&test_db),
        &format!("/v1/playlists/{id}"),
        "",
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the delete succeeds");
    assert_eq!(text, "", "the success body is empty");

    let (status, text, content_type) = delete_text(
        registration_app(&test_db),
        &format!("/v1/playlists/{id}/"),
        "",
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "the playlist is gone");
    assert_eq!(text, "Playlist not found.");
    assert!(
        content_type.is_some_and(|value| value.starts_with("text/plain")),
        "the failure is plain text"
    );

    let (status, value) =
        get_json(registration_app(&test_db), "/v1/playlists/", Some(&token)).await;
    assert_eq!(status, StatusCode::OK, "the list succeeds");
    assert!(
        value.as_array().expect("an array is returned").is_empty(),
        "the playlist is gone from the list"
    );

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ltsync_playlists_isolated_between_users() {
    let test_db = TestDb::new().await;
    let alice = v1_register(registration_app(&test_db), "syncisoa").await;
    let bob = v1_register(registration_app(&test_db), "syncisob").await;

    let body = json!({"title": "Alice's list"}).to_string();
    let (status, value) = post(
        registration_app(&test_db),
        "/v1/playlists",
        &body,
        Some(&alice),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the create succeeds");
    let id = value["id"].as_str().expect("the id is a string").to_owned();

    let body = json!([video(VIDEO_A)]).to_string();
    let (status, _, _) = post_text(
        registration_app(&test_db),
        &format!("/v1/playlists/{id}/videos"),
        &body,
        Some(&alice),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the append succeeds");

    let (status, text, _) = get_text(
        registration_app(&test_db),
        &format!("/v1/playlists/{id}"),
        Some(&bob),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "bob cannot get alice's playlist"
    );
    assert_eq!(text, "Playlist not found.");

    let (status, text, _) = patch_text(
        registration_app(&test_db),
        &format!("/v1/playlists/{id}"),
        r#"{"title": "Stolen"}"#,
        Some(&bob),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "bob cannot patch alice's playlist"
    );
    assert_eq!(text, "Playlist not found.");

    let (status, text, _) = delete_text(
        registration_app(&test_db),
        &format!("/v1/playlists/{id}"),
        "",
        Some(&bob),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "bob cannot delete alice's playlist"
    );
    assert_eq!(text, "Playlist not found.");

    let (status, text, _) = post_text(
        registration_app(&test_db),
        &format!("/v1/playlists/{id}/videos"),
        &body,
        Some(&bob),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "bob cannot append to alice's playlist"
    );
    assert_eq!(text, "Playlist not found.");

    let (status, text, _) = delete_text(
        registration_app(&test_db),
        &format!("/v1/playlists/{id}/videos/{VIDEO_A}"),
        "",
        Some(&bob),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "bob cannot remove from alice's playlist"
    );
    assert_eq!(text, "Playlist not found.");

    let (status, value) = get_json(registration_app(&test_db), "/v1/playlists/", Some(&bob)).await;
    assert_eq!(status, StatusCode::OK, "bob's list succeeds");
    assert!(
        value.as_array().expect("an array is returned").is_empty(),
        "bob owns no playlist"
    );

    let (status, value) = get_json(
        registration_app(&test_db),
        &format!("/v1/playlists/{id}"),
        Some(&alice),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "alice's playlist is unchanged");
    assert_eq!(value["playlist"]["video_count"], 1);

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ltsync_playlists_validation() {
    let test_db = TestDb::new().await;
    let token = v1_register(registration_app(&test_db), "syncval").await;

    let blank = json!({"title": "   "}).to_string();
    let (status, text, content_type) = post_text(
        registration_app(&test_db),
        "/v1/playlists",
        &blank,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "a blank title is 400");
    assert_eq!(text, "Invalid request sent.");
    assert!(
        content_type.is_some_and(|value| value.starts_with("text/plain")),
        "the failure is plain text"
    );

    let missing = json!({}).to_string();
    let (status, _, _) = post_text(
        registration_app(&test_db),
        "/v1/playlists",
        &missing,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "a missing title is 400");

    let long = json!({"title": "x".repeat(101)}).to_string();
    let (status, _, _) = post_text(
        registration_app(&test_db),
        "/v1/playlists",
        &long,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "a long title is 400");

    let long_description = json!({"title": "Ok", "description": "x".repeat(1001)}).to_string();
    let (status, _, _) = post_text(
        registration_app(&test_db),
        "/v1/playlists",
        &long_description,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "a long description is 400");

    let body = json!({"title": "Videos"}).to_string();
    let (status, value) = post(
        registration_app(&test_db),
        "/v1/playlists",
        &body,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "create succeeds");
    let id = value["id"].as_str().expect("the id is a string").to_owned();

    let bad_id = json!([{ "id": "not a video id", "title": "t", "thumbnail_url": "", "duration": -1, "upload_date": 0, "uploader": { "id": CHANNEL, "name": "U", "avatar": null, "verified": false }}]).to_string();
    let (status, text, _) = post_text(
        registration_app(&test_db),
        &format!("/v1/playlists/{id}/videos"),
        &bad_id,
        Some(&token),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "an invalid video id is 400"
    );
    assert_eq!(text, "Invalid request sent.");

    let not_an_array = json!({}).to_string();
    let (status, text, _) = post_text(
        registration_app(&test_db),
        &format!("/v1/playlists/{id}/videos"),
        &not_an_array,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "a non-array body is 400");
    assert_eq!(text, "Invalid request sent.");

    let too_many = json!(vec![video(VIDEO_A); MAX_VIDEOS + 1]).to_string();
    let (status, text, _) = post_text(
        registration_app(&test_db),
        &format!("/v1/playlists/{id}/videos"),
        &too_many,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "too many videos is 400");
    assert_eq!(text, "Invalid request sent.");

    let (status, text, _) = get_text(
        registration_app(&test_db),
        "/v1/playlists/not-a-uuid",
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "a non-uuid id is 404");
    assert_eq!(text, "Playlist not found.");

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ltsync_playlists_require_token() {
    let test_db = TestDb::new().await;

    let (status, text, content_type) =
        get_text(registration_app(&test_db), "/v1/playlists/", None).await;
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
        "/v1/playlists/",
        Some("not a real jwt"),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "the list with a bogus token is 401"
    );

    let (status, _text, content_type) = post_text(
        registration_app(&test_db),
        "/v1/playlists",
        r#"{"title": "Nope"}"#,
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "create without a token is 401"
    );
    assert!(
        content_type.is_some_and(|value| value.starts_with("text/plain")),
        "create is plain text"
    );

    let (status, _, _) = post_text(
        registration_app(&test_db),
        "/v1/playlists",
        r#"{"title": "Nope"}"#,
        Some("not a real jwt"),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "create with a bogus token is 401"
    );

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ltsync_playlists_share_data_with_piped() {
    let test_db = TestDb::new().await;
    let token = v1_register(registration_app(&test_db), "syncshare").await;

    let (status, value) = post(
        registration_app(&test_db),
        "/user/playlists/create",
        r#"{"name": "Shared"}"#,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the Piped create succeeds");
    let id = value["playlistId"]
        .as_str()
        .expect("a playlistId is returned")
        .to_owned();

    let (status, value) =
        get_json(registration_app(&test_db), "/v1/playlists/", Some(&token)).await;
    assert_eq!(status, StatusCode::OK, "the v1 list succeeds");
    let playlists = value.as_array().expect("an array is returned");
    assert_eq!(playlists.len(), 1, "the Piped playlist is visible");
    assert_eq!(playlists[0]["id"], id, "the id matches");
    assert_eq!(playlists[0]["title"], "Shared", "the name is the title");

    let body = json!([video(VIDEO_A)]).to_string();
    let (status, _, _) = post_text(
        registration_app(&test_db),
        &format!("/v1/playlists/{id}/videos"),
        &body,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the v1 append succeeds");

    let (status, value) = get_json(
        registration_app(&test_db),
        &format!("/playlists/{id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the public Piped GET succeeds");
    let streams = value["relatedStreams"].as_array().expect("stream items");
    assert_eq!(streams.len(), 1, "the v1 video is visible");
    assert_eq!(streams[0]["url"], format!("/watch?v={VIDEO_A}"));
    assert_eq!(
        streams[0]["title"],
        format!("Title of {VIDEO_A}"),
        "the stored snapshot title is returned"
    );

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ltsync_playlists_reject_overlong_video_fields() {
    let test_db = TestDb::new().await;
    let token = v1_register(registration_app(&test_db), "syncovl").await;

    let (status, value) = post(
        registration_app(&test_db),
        "/v1/playlists",
        &json!({"title": "Videos"}).to_string(),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "create succeeds");
    let id = value["id"].as_str().expect("the playlist id");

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
        let body = json!([mutated]).to_string();
        let (status, text, _) = post_text(
            registration_app(&test_db),
            &format!("/v1/playlists/{id}/videos"),
            &body,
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
    let body = json!([at_limit]).to_string();
    let (status, _, _) = post_text(
        registration_app(&test_db),
        &format!("/v1/playlists/{id}/videos"),
        &body,
        Some(&token),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "values exactly at the limit are accepted"
    );

    let (status, _, _) = delete_text(
        registration_app(&test_db),
        &format!("/v1/playlists/{id}/videos/{VIDEO_A}"),
        "",
        Some(&token),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "the at-limit video is stored (the delete finds it)"
    );

    test_db.drop_schema().await;
}
