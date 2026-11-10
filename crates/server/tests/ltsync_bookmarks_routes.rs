//! Integration tests for the v1 playlist-bookmark routes: the list, the
//! single get, the upsert and the delete.
//!
//! The disabled-without-database test always runs; the routes that need the
//! test database are marked ignored.

mod common;

use axum::http::StatusCode;
use common::accounts::{
    NOT_ENABLED, app, delete_text, get_json, get_text, post, post_text, registration_app,
};
use db::TestDb;
use serde_json::{Value, json};
use server::server_config::ServerConfig;

/// Fake channel id: "UC" plus 22 characters, 24 in total.
const CHANNEL: &str = "UCabcdefghijklmnopqrstuv";
const PLAYLIST_A: &str = "PLaaaaaaaaaaaaaaaaaaaa";
const PLAYLIST_B: &str = "PLbbbbbbbbbbbbbbbbbbbb";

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

/// The keys of a JSON object, sorted, for exact key assertions.
fn keys(value: &Value) -> Vec<&str> {
    let mut keys: Vec<&str> = value
        .as_object()
        .expect("the value is an object")
        .keys()
        .map(|key| key.as_str())
        .collect();
    keys.sort_unstable();
    keys
}

/// A bookmark for the given playlist id and title with the rest of the
/// fixed fields.
fn bookmark(playlist_id: &str, title: &str) -> String {
    json!({
        "playlist": {
            "id": playlist_id,
            "title": title,
            "description": "A description",
            "thumbnail_url": format!("https://fake/thumb/{playlist_id}"),
            "video_count": 7
        },
        "uploader": {
            "id": CHANNEL,
            "name": "Uploader",
            "avatar": "https://fake/avatar",
            "verified": true
        }
    })
    .to_string()
}

#[tokio::test]
async fn ltsync_bookmarks_routes_are_disabled_without_database() {
    let (status, text, content_type) = get_text(
        app(&ServerConfig::default(), None),
        "/v1/playlist_bookmarks/",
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
async fn ltsync_bookmarks_post_get_round_trip() {
    let test_db = TestDb::new().await;
    let token = v1_register(registration_app(&test_db), "bookmarka").await;

    let body = r#"{"playlist": {"id": "PLcccccccccccccccccccc", "title": "  A title  ", "description": "  A description  ", "thumbnail_url": null, "video_count": null}, "uploader": {"id": "UCdddddddddddddddddddd", "name": "D Uploader", "avatar": null, "verified": false}}"#;
    let (status, value) = post(
        registration_app(&test_db),
        "/v1/playlist_bookmarks",
        body,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the upsert succeeds");
    assert_eq!(
        keys(&value),
        ["playlist", "uploader"],
        "the echo has the two top-level keys"
    );

    let (status, value) = get_json(
        registration_app(&test_db),
        "/v1/playlist_bookmarks/PLcccccccccccccccccccc",
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the single get succeeds");
    assert_eq!(
        keys(&value),
        ["playlist", "uploader"],
        "the two top-level keys"
    );
    assert_eq!(
        keys(&value["playlist"]),
        ["description", "id", "thumbnail_url", "title", "video_count"],
        "the playlist keys"
    );
    assert_eq!(
        keys(&value["uploader"]),
        ["avatar", "id", "name", "verified"],
        "the uploader keys"
    );
    assert_eq!(
        value["playlist"]["title"], "A title",
        "the title is trimmed"
    );
    assert_eq!(
        value["playlist"]["description"], "A description",
        "the description is trimmed"
    );
    assert!(
        value["playlist"]["thumbnail_url"].is_null(),
        "the thumbnail stays null"
    );
    assert!(
        value["playlist"]["video_count"].is_null(),
        "the video count stays null"
    );
    assert!(
        value["uploader"]["avatar"].is_null(),
        "the avatar stays null"
    );

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ltsync_bookmarks_post_upserts() {
    let test_db = TestDb::new().await;
    let token = v1_register(registration_app(&test_db), "bookmarkb").await;

    let first = bookmark(PLAYLIST_A, "First title");
    let (status, value) = post(
        registration_app(&test_db),
        "/v1/playlist_bookmarks/",
        &first,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the first upsert succeeds");
    assert_eq!(value["playlist"]["title"], "First title");

    let second = json!({
        "playlist": {
            "id": PLAYLIST_A,
            "title": "Second title",
            "description": "Second description",
            "thumbnail_url": null,
            "video_count": null
        },
        "uploader": {
            "id": "UCeeeeeeeeeeeeeeeeeeee",
            "name": "Second uploader",
            "avatar": null,
            "verified": false
        }
    })
    .to_string();
    let (status, value) = post(
        registration_app(&test_db),
        "/v1/playlist_bookmarks/",
        &second,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the second upsert succeeds");
    assert_eq!(
        value["playlist"]["title"], "Second title",
        "the echo is the new entry"
    );

    let (status, value) = get_json(
        registration_app(&test_db),
        &format!("/v1/playlist_bookmarks/{PLAYLIST_A}"),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the single get succeeds");
    assert_eq!(
        value["playlist"]["title"], "Second title",
        "the upsert replaced the title"
    );
    assert_eq!(
        value["playlist"]["description"], "Second description",
        "the upsert replaced the description"
    );
    assert!(
        value["playlist"]["thumbnail_url"].is_null(),
        "the upsert replaced the thumbnail"
    );
    assert!(
        value["playlist"]["video_count"].is_null(),
        "the upsert replaced the video count"
    );
    assert_eq!(value["uploader"]["id"], "UCeeeeeeeeeeeeeeeeeeee");
    assert_eq!(value["uploader"]["name"], "Second uploader");
    assert_eq!(value["uploader"]["verified"], false);

    let (status, value) = get_json(
        registration_app(&test_db),
        "/v1/playlist_bookmarks/",
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the list succeeds");
    let list = value.as_array().expect("the list is an array");
    assert_eq!(list.len(), 1, "the upsert kept one entry");
    assert_eq!(list[0]["playlist"]["id"], PLAYLIST_A);

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ltsync_bookmarks_list_newest_first_both_slash_forms() {
    let test_db = TestDb::new().await;
    let token = v1_register(registration_app(&test_db), "bookmarkc").await;

    let first = bookmark(PLAYLIST_A, "First title");
    let (status, _) = post(
        registration_app(&test_db),
        "/v1/playlist_bookmarks/",
        &first,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the first upsert succeeds");
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    let second = bookmark(PLAYLIST_B, "Second title");
    let (status, _) = post(
        registration_app(&test_db),
        "/v1/playlist_bookmarks/",
        &second,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the second upsert succeeds");

    let (status, value) = get_json(
        registration_app(&test_db),
        "/v1/playlist_bookmarks/",
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the list with a slash succeeds");
    let list = value.as_array().expect("the list is an array");
    assert_eq!(list.len(), 2, "both bookmarks are listed");
    assert_eq!(
        list[0]["playlist"]["id"], PLAYLIST_B,
        "the newest added is first"
    );
    assert_eq!(list[1]["playlist"]["id"], PLAYLIST_A, "the oldest is last");

    let (status, value) = get_json(
        registration_app(&test_db),
        "/v1/playlist_bookmarks",
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the list without a slash succeeds");
    let list = value.as_array().expect("the list is an array");
    assert_eq!(list.len(), 2, "both bookmarks are listed");
    assert_eq!(
        list[0]["playlist"]["id"], PLAYLIST_B,
        "the newest added is first"
    );

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ltsync_bookmarks_get_absent_404() {
    let test_db = TestDb::new().await;
    let token = v1_register(registration_app(&test_db), "bookmarkd").await;

    let (status, text, content_type) = get_text(
        registration_app(&test_db),
        &format!("/v1/playlist_bookmarks/{PLAYLIST_A}"),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "the absent get is 404");
    assert_eq!(
        text, "Bookmark not found.",
        "the absent get is the plain-text notice"
    );
    assert!(
        content_type.is_some_and(|value| value.starts_with("text/plain")),
        "the absent get is plain text"
    );

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ltsync_bookmarks_delete() {
    let test_db = TestDb::new().await;
    let token = v1_register(registration_app(&test_db), "bookmarke").await;

    let body = bookmark(PLAYLIST_A, "First title");
    let (status, _) = post(
        registration_app(&test_db),
        "/v1/playlist_bookmarks/",
        &body,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the upsert succeeds");

    let (status, text, _) = delete_text(
        registration_app(&test_db),
        &format!("/v1/playlist_bookmarks/{PLAYLIST_A}"),
        "",
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the delete succeeds");
    assert!(text.is_empty(), "the delete has an empty body");

    let (status, text, _) = get_text(
        registration_app(&test_db),
        &format!("/v1/playlist_bookmarks/{PLAYLIST_A}"),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "the deleted get is 404");
    assert_eq!(text, "Bookmark not found.", "the deleted get is the notice");

    let (status, text, _) = delete_text(
        registration_app(&test_db),
        &format!("/v1/playlist_bookmarks/{PLAYLIST_B}"),
        "",
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "deleting an absent bookmark is 200");
    assert!(text.is_empty(), "the absent delete has an empty body");

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ltsync_bookmarks_validation() {
    let test_db = TestDb::new().await;
    let token = v1_register(registration_app(&test_db), "bookmarkf").await;

    let long_thumbnail = "x".repeat(2049);
    let long_name = "n".repeat(201);
    let cases: [(&str, String); 7] = [
        ("a blank title is 400", bookmark(PLAYLIST_A, "   ")),
        (
            "a playlist id with a space is 400",
            bookmark("PL bad id", "A title"),
        ),
        (
            "an overlong thumbnail is 400",
            json!({
                "playlist": {
                    "id": PLAYLIST_A,
                    "title": "A title",
                    "description": "A description",
                    "thumbnail_url": long_thumbnail,
                    "video_count": 1
                },
                "uploader": {
                    "id": CHANNEL,
                    "name": "Uploader",
                    "avatar": null,
                    "verified": true
                }
            })
            .to_string(),
        ),
        (
            "an overlong uploader name is 400",
            json!({
                "playlist": {
                    "id": PLAYLIST_A,
                    "title": "A title",
                    "description": "A description",
                    "thumbnail_url": null,
                    "video_count": 1
                },
                "uploader": {
                    "id": CHANNEL,
                    "name": long_name,
                    "avatar": null,
                    "verified": true
                }
            })
            .to_string(),
        ),
        (
            "a negative video count is 400",
            json!({
                "playlist": {
                    "id": PLAYLIST_A,
                    "title": "A title",
                    "description": "A description",
                    "thumbnail_url": null,
                    "video_count": -1
                },
                "uploader": {
                    "id": CHANNEL,
                    "name": "Uploader",
                    "avatar": null,
                    "verified": true
                }
            })
            .to_string(),
        ),
        (
            "a missing uploader is 400",
            json!({
                "playlist": {
                    "id": PLAYLIST_A,
                    "title": "A title",
                    "description": "A description",
                    "thumbnail_url": null,
                    "video_count": 1
                }
            })
            .to_string(),
        ),
        ("a non-object body is 400", "[1, 2]".to_owned()),
    ];
    for (message, body) in cases {
        let (status, text, content_type) = post_text(
            registration_app(&test_db),
            "/v1/playlist_bookmarks/",
            &body,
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

    let (status, text, _) = get_text(
        registration_app(&test_db),
        "/v1/playlist_bookmarks/PL.dotted",
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "a bad path id is 404");
    assert_eq!(
        text, "Bookmark not found.",
        "a bad path id is the plain-text notice"
    );

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ltsync_bookmarks_isolated_between_users() {
    let test_db = TestDb::new().await;
    let user_a = v1_register(registration_app(&test_db), "bookmarke_a").await;
    let user_b = v1_register(registration_app(&test_db), "bookmarke_b").await;

    let body = bookmark(PLAYLIST_A, "First title");
    let (status, _) = post(
        registration_app(&test_db),
        "/v1/playlist_bookmarks/",
        &body,
        Some(&user_a),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the upsert succeeds");

    let (status, value) = get_json(
        registration_app(&test_db),
        "/v1/playlist_bookmarks/",
        Some(&user_b),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the list succeeds");
    let list = value.as_array().expect("the list is an array");
    assert!(list.is_empty(), "the other user has no bookmarks");

    let (status, text, _) = get_text(
        registration_app(&test_db),
        &format!("/v1/playlist_bookmarks/{PLAYLIST_A}"),
        Some(&user_b),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "the get is 404");
    assert_eq!(text, "Bookmark not found.", "the get is the notice");

    let (status, _, _) = delete_text(
        registration_app(&test_db),
        &format!("/v1/playlist_bookmarks/{PLAYLIST_A}"),
        "",
        Some(&user_b),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the delete is 200");

    let (status, value) = get_json(
        registration_app(&test_db),
        &format!("/v1/playlist_bookmarks/{PLAYLIST_A}"),
        Some(&user_a),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "the other user's bookmark is untouched"
    );
    assert_eq!(value["playlist"]["title"], "First title");

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ltsync_bookmarks_require_token() {
    let test_db = TestDb::new().await;

    let (status, text, content_type) =
        get_text(registration_app(&test_db), "/v1/playlist_bookmarks/", None).await;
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
        "/v1/playlist_bookmarks/",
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
        "/v1/playlist_bookmarks/",
        &bookmark(PLAYLIST_A, "First title"),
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

    test_db.drop_schema().await;
}
