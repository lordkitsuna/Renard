//! Integration tests for the /x/playlist-prefs routes: list, upsert and
//! delete of the per-playlist remember-positions flag.
//!
//! The routes without a database need no network; the account routes need
//! the test database and are marked ignored.

mod common;

use axum::http::StatusCode;
use common::accounts::{
    INVALID_REQUEST, INVALID_SESSION, NOT_ENABLED, app, delete, get_json, post, put, register,
    registration_app,
};
use db::TestDb;
use server::server_config::ServerConfig;

#[tokio::test]
async fn playlist_prefs_404_without_database() {
    let router = app(&ServerConfig::default(), None);
    let (status, value) = get_json(router.clone(), "/x/playlist-prefs", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "GET is 404");
    assert_eq!(value["error"], NOT_ENABLED, "GET");
    let (status, value) = put(
        router.clone(),
        "/x/playlist-prefs/abc",
        r#"{"rememberPositions": true}"#,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "PUT is 404");
    assert_eq!(value["error"], NOT_ENABLED, "PUT");
    let (status, _value) = delete(router, "/x/playlist-prefs/abc", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "DELETE is 404");
}

#[tokio::test]
#[ignore = "requires test database"]
async fn playlist_prefs_require_token() {
    let test_db = TestDb::new().await;
    let router = registration_app(&test_db);
    for call in [
        (
            get_json(router.clone(), "/x/playlist-prefs", None).await,
            "GET without token",
        ),
        (
            get_json(router.clone(), "/x/playlist-prefs", Some("bogus")).await,
            "GET with invalid token",
        ),
        (
            put(router.clone(), "/x/playlist-prefs/abc", "{}", None).await,
            "PUT without token",
        ),
        (
            delete(router.clone(), "/x/playlist-prefs/abc", None).await,
            "DELETE without token",
        ),
    ] {
        let ((status, value), _label) = call;
        assert_eq!(
            status,
            StatusCode::UNAUTHORIZED,
            "the route rejects the request"
        );
        assert_eq!(
            value["error"], INVALID_SESSION,
            "the 401 matches the /x/history shape"
        );
        assert_eq!(
            value["message"], INVALID_SESSION,
            "the 401 carries the readable text"
        );
    }
}

#[tokio::test]
#[ignore = "requires test database"]
async fn playlist_prefs_put_list_delete_round_trip() {
    let test_db = TestDb::new().await;
    let router = registration_app(&test_db);
    let token = register(router.clone(), "alice").await;

    let (status, value) = put(
        router.clone(),
        "/x/playlist-prefs/pl_1",
        r#"{"rememberPositions": false}"#,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the upsert succeeds");
    assert_eq!(value["playlistId"], "pl_1", "the id is echoed");
    assert_eq!(value["rememberPositions"], false, "the flag is echoed");

    let (status, value) = get_json(router.clone(), "/x/playlist-prefs", Some(&token)).await;
    assert_eq!(status, StatusCode::OK, "the list succeeds");
    assert_eq!(
        value.as_array().expect("an array").len(),
        1,
        "one pref is stored"
    );
    assert_eq!(value[0]["playlistId"], "pl_1");
    assert_eq!(value[0]["rememberPositions"], false);

    let (status, value) = delete(router.clone(), "/x/playlist-prefs/pl_1", Some(&token)).await;
    assert_eq!(status, StatusCode::OK, "the delete succeeds");
    assert_eq!(value["message"], "ok", "the delete is acknowledged");

    let (status, value) = get_json(router, "/x/playlist-prefs", Some(&token)).await;
    assert_eq!(status, StatusCode::OK, "the list succeeds after the delete");
    assert_eq!(
        value.as_array().expect("an array").len(),
        0,
        "no pref remains"
    );
}

#[tokio::test]
#[ignore = "requires test database"]
async fn playlist_prefs_put_upserts_value() {
    let test_db = TestDb::new().await;
    let router = registration_app(&test_db);
    let token = register(router.clone(), "alice").await;

    let (status, value) = put(
        router.clone(),
        "/x/playlist-prefs/pl_1",
        r#"{"rememberPositions": true}"#,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the first upsert succeeds");
    assert_eq!(value["rememberPositions"], true);

    let (status, value) = put(
        router.clone(),
        "/x/playlist-prefs/pl_1",
        r#"{"rememberPositions": false}"#,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the second upsert succeeds");
    assert_eq!(value["rememberPositions"], false, "the new flag is echoed");

    let (_status, value) = get_json(router, "/x/playlist-prefs", Some(&token)).await;
    let items = value.as_array().expect("an array");
    assert_eq!(items.len(), 1, "the upsert did not add a row");
    assert_eq!(
        items[0]["rememberPositions"], false,
        "the stored flag is updated"
    );
}

#[tokio::test]
#[ignore = "requires test database"]
async fn playlist_prefs_isolated_between_users() {
    let test_db = TestDb::new().await;
    let router = registration_app(&test_db);
    let alice = register(router.clone(), "alice").await;
    let bob = register(router.clone(), "bob").await;

    let (status, _value) = put(
        router.clone(),
        "/x/playlist-prefs/pl_shared",
        r#"{"rememberPositions": false}"#,
        Some(&alice),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "alice stores her pref");

    let (status, value) = get_json(router.clone(), "/x/playlist-prefs", Some(&bob)).await;
    assert_eq!(status, StatusCode::OK, "bob lists his prefs");
    assert!(
        value.as_array().expect("an array").is_empty(),
        "bob does not see alice's pref"
    );

    let (status, _value) = delete(router.clone(), "/x/playlist-prefs/pl_shared", Some(&bob)).await;
    assert_eq!(status, StatusCode::OK, "bob's delete succeeds");

    let (_status, value) = get_json(router, "/x/playlist-prefs", Some(&alice)).await;
    let items = value.as_array().expect("an array");
    assert_eq!(items.len(), 1, "bob's delete did not touch alice's row");
    assert_eq!(items[0]["playlistId"], "pl_shared");
}

#[tokio::test]
#[ignore = "requires test database"]
async fn playlist_prefs_validation() {
    let test_db = TestDb::new().await;
    let router = registration_app(&test_db);
    let token = register(router.clone(), "alice").await;

    for (label, bad_id) in [
        ("a dot", "a.b".to_string()),
        ("129 characters", "x".repeat(129)),
    ] {
        let path = format!("/x/playlist-prefs/{bad_id}");
        let (status, value) = put(
            router.clone(),
            &path,
            r#"{"rememberPositions": true}"#,
            Some(&token),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "PUT with {label} rejects the id"
        );
        assert_eq!(value["error"], INVALID_REQUEST, "PUT with {label}");
    }

    let (status, value) = put(router.clone(), "/x/playlist-prefs/pl_1", "{}", Some(&token)).await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "a missing field is rejected"
    );
    assert_eq!(value["error"], INVALID_REQUEST, "missing field");

    let (status, value) = put(
        router.clone(),
        "/x/playlist-prefs/pl_1",
        r#"{"rememberPositions": "no"}"#,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "a non-bool is rejected");
    assert_eq!(value["error"], INVALID_REQUEST, "non-bool");

    let (status, value) = delete(router.clone(), "/x/playlist-prefs/a.b", Some(&token)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "DELETE rejects the id");
    assert_eq!(value["error"], INVALID_REQUEST, "DELETE id");
}

#[tokio::test]
#[ignore = "requires test database"]
async fn playlist_prefs_delete_is_idempotent() {
    let test_db = TestDb::new().await;
    let router = registration_app(&test_db);
    let token = register(router.clone(), "alice").await;

    let (status, _value) = delete(router.clone(), "/x/playlist-prefs/absent", Some(&token)).await;
    assert_eq!(status, StatusCode::OK, "deleting an absent pref succeeds");
    assert_eq!(status, StatusCode::OK, "deleting it again still succeeds");

    let (status, _value) = put(
        router.clone(),
        "/x/playlist-prefs/absent",
        r#"{"rememberPositions": false}"#,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the upsert succeeds");
    let (status, _value) = delete(router.clone(), "/x/playlist-prefs/absent", Some(&token)).await;
    assert_eq!(status, StatusCode::OK, "the first delete succeeds");
    let (status, _value) = delete(router, "/x/playlist-prefs/absent", Some(&token)).await;
    assert_eq!(status, StatusCode::OK, "the second delete succeeds");
}

#[tokio::test]
#[ignore = "requires test database"]
async fn playlist_prefs_removed_when_own_playlist_deleted() {
    let test_db = TestDb::new().await;
    let router = registration_app(&test_db);
    let token = register(router.clone(), "alice").await;

    let (status, value) = post(
        router.clone(),
        "/user/playlists/create",
        r#"{"name": "My list"}"#,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the playlist is created");
    let playlist_id = value["playlistId"].as_str().expect("the id is returned");

    let (status, _value) = put(
        router.clone(),
        &format!("/x/playlist-prefs/{playlist_id}"),
        r#"{"rememberPositions": false}"#,
        Some(&token),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "the pref is stored for the playlist"
    );

    let (status, _value) = post(
        router.clone(),
        "/user/playlists/delete",
        &format!(r#"{{"playlistId": "{playlist_id}"}}"#),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the playlist is deleted");

    let (_status, value) = get_json(router, "/x/playlist-prefs", Some(&token)).await;
    let items = value
        .as_array()
        .expect("an array")
        .iter()
        .filter(|item| item["playlistId"] == playlist_id)
        .count();
    assert_eq!(items, 0, "the pref of the deleted playlist is gone");
}
