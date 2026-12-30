//! Integration tests for the user playlist routes: the /user/playlists/*
//! routes, /import/playlist and the UUID branch of the public
//! GET /playlists/{id}.
//!
//! The routes without a database need no network; the account routes need the
//! test database and are marked ignored.

mod common;

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use common::accounts::{
    INVALID_REQUEST, INVALID_SESSION, NOT_ENABLED, app, get_json, patch, post, post_text, register,
    registration_app,
};
use db::TestDb;
use serde_json::{Value, json};
use server::server_config::ServerConfig;
use tower::ServiceExt;

const PLAYLIST_ID: &str = "aabbccdd-1122-3344-5566-778899aabbcc";
const MISSING_ID: &str = "f0e1d2c3-b4a5-9687-8899-aabbccddeeff";
const VIDEO_A: &str = "aBcDeFgHiJk";
const VIDEO_B: &str = "kLmNoPqRsTu";
const VIDEO_C: &str = "vWxYzAbCdEf";

/// The playlist id from a create or import response.
fn playlist_id(value: &Value) -> String {
    value["playlistId"]
        .as_str()
        .expect("a playlistId is returned")
        .to_owned()
}

/// Gets the public playlist JSON for the given id.
async fn public(router: impl Into<axum::Router>, id: &str) -> (StatusCode, Value) {
    get_json(router.into(), &format!("/playlists/{id}"), None).await
}

#[tokio::test]
async fn user_playlist_routes_are_disabled_without_database() {
    let bodies = [
        ("/user/playlists/create", r#"{"name": "Mix"}"#),
        (
            "/user/playlists/rename",
            r#"{"playlistId": "x", "name": "Mix"}"#,
        ),
        ("/user/playlists/delete", r#"{"playlistId": "x"}"#),
        (
            "/user/playlists/add",
            r#"{"playlistId": "x", "videoId": "aBcDeFgHiJk"}"#,
        ),
        (
            "/user/playlists/remove",
            r#"{"playlistId": "x", "index": 0}"#,
        ),
        ("/user/playlists/clear", r#"{"playlistId": "x"}"#),
        (
            "/import/playlist",
            r#"{"playlistName": "Mix", "videoIds": []}"#,
        ),
    ];
    for (path, body) in bodies {
        let (status, value) = post(app(&ServerConfig::default(), None), path, body, None).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{path} is 404");
        assert_eq!(value["error"], NOT_ENABLED, "{path}");
    }

    let (status, _value) = patch(
        app(&ServerConfig::default(), None),
        "/user/playlists/description",
        r#"{"playlistId": "x", "description": "d"}"#,
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "PATCH /user/playlists/description is 404"
    );

    let (status, value) =
        get_json(app(&ServerConfig::default(), None), "/user/playlists", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "GET /user/playlists is 404");
    assert_eq!(value["error"], NOT_ENABLED);
}

#[tokio::test]
async fn public_playlist_uuid_is_disabled_without_database() {
    let (status, value) = get_json(
        app(&ServerConfig::default(), None),
        &format!("/playlists/{PLAYLIST_ID}"),
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "GET /playlists/<uuid> is 404"
    );
    assert_eq!(value["error"], NOT_ENABLED);

    let (status, _value) = get_json(
        app(&ServerConfig::default(), None),
        &format!("/nextpage/playlists/{PLAYLIST_ID}"),
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "GET /nextpage/playlists/<uuid> is 404"
    );
}

#[tokio::test]
#[ignore = "requires test database"]
async fn playlist_lifecycle_round_trip() {
    let test_db = TestDb::new().await;
    let token = register(registration_app(&test_db), "alice").await;

    let (status, value) = post(
        registration_app(&test_db),
        "/user/playlists/create",
        r#"{"name": "  Mix  "}"#,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "create succeeds");
    let id = playlist_id(&value);

    let (status, value) =
        get_json(registration_app(&test_db), "/user/playlists", Some(&token)).await;
    assert_eq!(status, StatusCode::OK, "list succeeds");
    let playlists = value.as_array().expect("an array is returned");
    assert_eq!(playlists.len(), 1, "one playlist is listed");
    assert_eq!(playlists[0]["id"], id);
    assert_eq!(playlists[0]["name"], "Mix", "the name is trimmed");
    assert_eq!(playlists[0]["shortDescription"], "");
    assert_eq!(playlists[0]["videos"], 0);

    let (status, value) = post(
        registration_app(&test_db),
        "/user/playlists/rename",
        &json!({"playlistId": id, "name": "Renamed"}).to_string(),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "rename succeeds");
    assert_eq!(value["message"], "ok");

    let (status, value) = patch(
        registration_app(&test_db),
        "/user/playlists/description",
        &json!({"playlistId": id, "description": "my description"}).to_string(),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the description is set");
    assert_eq!(value["message"], "ok");

    let (status, value) =
        get_json(registration_app(&test_db), "/user/playlists", Some(&token)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value[0]["name"], "Renamed");
    assert_eq!(value[0]["shortDescription"], "my description");

    let (status, value) = post(
        registration_app(&test_db),
        "/user/playlists/delete",
        &json!({"playlistId": id}).to_string(),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "delete succeeds");
    assert_eq!(value["message"], "ok");

    let (status, value) =
        get_json(registration_app(&test_db), "/user/playlists", Some(&token)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value, json!([]), "the playlist is gone");

    let (status, value) = post(
        registration_app(&test_db),
        "/user/playlists/create",
        r#"{"name": "  "}"#,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "an empty name is rejected");
    assert_eq!(value["error"], INVALID_REQUEST);

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn add_remove_clear_keeps_positions_dense() {
    let test_db = TestDb::new().await;
    let token = register(registration_app(&test_db), "alice").await;
    let (status, value) = post(
        registration_app(&test_db),
        "/user/playlists/create",
        r#"{"name": "Mix"}"#,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let id = playlist_id(&value);

    let (status, value) = post(
        registration_app(&test_db),
        "/user/playlists/add",
        &json!({"playlistId": id, "videoIds": [VIDEO_A, VIDEO_B]}).to_string(),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the array form is added");
    assert_eq!(value["message"], "ok");

    let (status, value) = post(
        registration_app(&test_db),
        "/user/playlists/add",
        &json!({"playlistId": id, "videoId": VIDEO_C}).to_string(),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the single form is added");
    assert_eq!(value["message"], "ok");

    let (status, value) =
        get_json(registration_app(&test_db), "/user/playlists", Some(&token)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value[0]["videos"], 3, "all three videos are stored");

    let (status, value) = public(registration_app(&test_db), &id).await;
    assert_eq!(status, StatusCode::OK, "the public GET succeeds");
    let streams = value["relatedStreams"].as_array().expect("stream items");
    assert_eq!(streams.len(), 3, "one stream item per video");
    assert_eq!(streams[0]["url"], format!("/watch?v={VIDEO_A}"));
    assert_eq!(streams[0]["type"], "stream");
    assert_eq!(streams[0]["title"], VIDEO_A, "no snapshot, title is the id");
    assert_eq!(streams[1]["title"], VIDEO_B);
    assert_eq!(streams[2]["title"], VIDEO_C);

    let (status, value) = post(
        registration_app(&test_db),
        "/user/playlists/remove",
        &json!({"playlistId": id, "index": 1}).to_string(),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "removing index 1 succeeds");
    assert_eq!(value["message"], "ok");

    let (status, value) = public(registration_app(&test_db), &id).await;
    assert_eq!(status, StatusCode::OK);
    let streams = value["relatedStreams"].as_array().expect("stream items");
    assert_eq!(streams.len(), 2);
    assert_eq!(streams[0]["title"], VIDEO_A, "the first stays");
    assert_eq!(streams[1]["title"], VIDEO_C, "the last shifts up");

    let (status, value) = post(
        registration_app(&test_db),
        "/user/playlists/clear",
        &json!({"playlistId": id}).to_string(),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "clear succeeds");
    assert_eq!(value["message"], "ok");

    let (_status, value) =
        get_json(registration_app(&test_db), "/user/playlists", Some(&token)).await;
    assert_eq!(value[0]["videos"], 0, "the playlist is empty");

    let (status, value) = post(
        registration_app(&test_db),
        "/user/playlists/remove",
        &json!({"playlistId": id, "index": 0}).to_string(),
        Some(&token),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "an out-of-range index is rejected"
    );
    assert_eq!(value["error"], INVALID_REQUEST);

    let (status, value) = post(
        registration_app(&test_db),
        "/user/playlists/add",
        &json!({"playlistId": id, "videoId": "not a video"}).to_string(),
        Some(&token),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "an invalid video id is rejected"
    );
    assert_eq!(value["error"], INVALID_REQUEST);

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn foreign_and_missing_playlists_are_indistinguishable() {
    let test_db = TestDb::new().await;
    let alice = register(registration_app(&test_db), "alice").await;
    let (status, value) = post(
        registration_app(&test_db),
        "/user/playlists/create",
        r#"{"name": "Alice list"}"#,
        Some(&alice),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let id = playlist_id(&value);

    let bob = register(registration_app(&test_db), "bob").await;
    let (status, foreign) = post(
        registration_app(&test_db),
        "/user/playlists/delete",
        &json!({"playlistId": id}).to_string(),
        Some(&bob),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "another user's playlist is not found"
    );
    assert_eq!(foreign["error"], "Playlist not found.");

    let (status, missing) = post(
        registration_app(&test_db),
        "/user/playlists/delete",
        &json!({"playlistId": MISSING_ID}).to_string(),
        Some(&bob),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(
        foreign, missing,
        "the foreign and the missing playlist return the same body"
    );

    let (status, value) = get_json(registration_app(&test_db), "/user/playlists", None).await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "an unauthenticated request is rejected"
    );
    assert_eq!(value["error"], INVALID_SESSION);
}

#[tokio::test]
#[ignore = "requires test database"]
async fn public_playlist_is_unauthenticated() {
    let test_db = TestDb::new().await;
    let token = register(registration_app(&test_db), "alice").await;
    let (status, value) = post(
        registration_app(&test_db),
        "/user/playlists/create",
        r#"{"name": "Mix"}"#,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let id = playlist_id(&value);

    let (status, value) = public(registration_app(&test_db), &id).await;
    assert_eq!(status, StatusCode::OK, "no session is needed");
    assert_eq!(value["name"], "Mix");
    assert_eq!(value["uploader"], "alice", "the owner is named");
    assert_eq!(value["nextpage"], Value::Null);
    assert_eq!(value["videos"], 0);
    assert_eq!(value["relatedStreams"], json!([]));

    let (status, value) = get_json(
        registration_app(&test_db),
        &format!("/nextpage/playlists/{id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the nextpage succeeds");
    assert_eq!(value["nextpage"], Value::Null);
    assert_eq!(value["relatedStreams"], json!([]));

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn import_playlist_object_and_array_forms() {
    let test_db = TestDb::new().await;
    let token = register(registration_app(&test_db), "alice").await;

    let (status, value) = post(
        registration_app(&test_db),
        "/import/playlist",
        &json!({
            "playlistName": "Imported",
            "videoIds": [VIDEO_A, format!("https://youtu.be/{VIDEO_B}")]
        })
        .to_string(),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the object form is imported");
    let id = playlist_id(&value);

    let (status, value) = public(registration_app(&test_db), &id).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value["name"], "Imported");
    let streams = value["relatedStreams"].as_array().expect("stream items");
    assert_eq!(streams.len(), 2, "the youtu.be URL is extracted");
    assert_eq!(streams[0]["title"], VIDEO_A);
    assert_eq!(streams[1]["title"], VIDEO_B);

    let (status, value) = post(
        registration_app(&test_db),
        "/import/playlist",
        &json!([{
            "name": "Array list",
            "videos": [format!("https://www.youtube.com/watch?v={VIDEO_C}")]
        }])
        .to_string(),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the array form is imported");
    let id = playlist_id(&value);

    let (status, value) = public(registration_app(&test_db), &id).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value["name"], "Array list");
    let streams = value["relatedStreams"].as_array().expect("stream items");
    assert_eq!(streams.len(), 1, "the watch URL is extracted");
    assert_eq!(streams[0]["title"], VIDEO_C);

    let (status, value) = post(
        registration_app(&test_db),
        "/import/playlist",
        r#"{"videoIds": []}"#,
        Some(&token),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "a missing name is rejected"
    );
    assert_eq!(value["error"], INVALID_REQUEST);

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn deleting_the_user_removes_the_playlists() {
    let test_db = TestDb::new().await;
    let token = register(registration_app(&test_db), "alice").await;
    let (status, value) = post(
        registration_app(&test_db),
        "/user/playlists/create",
        r#"{"name": "Mix"}"#,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let id = playlist_id(&value);

    let (status, _value) = post(
        registration_app(&test_db),
        "/user/delete",
        r#"{"password": "correct horse battery"}"#,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the account is deleted");

    let (status, value) = public(registration_app(&test_db), &id).await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "the playlist is gone with the user"
    );
    assert_eq!(value["error"], "Playlist not found.");

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn the_playlist_list_is_private_and_its_pictures_are_proxied() {
    let test_db = TestDb::new().await;
    let router = registration_app(&test_db);
    let token = register(router.clone(), "alice").await;
    let (status, playlist) = post(
        router.clone(),
        "/v1/playlists",
        r#"{"title": "Mix"}"#,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the playlist is created");
    let id = playlist["id"].as_str().expect("the id is returned");
    let video = json!([{
        "id": VIDEO_A,
        "title": "Song",
        "thumbnail_url": format!("https://i.ytimg.com/vi/{VIDEO_A}/hqdefault.jpg"),
        "duration": 60,
        "upload_date": 0,
        "uploader": {"id": "c", "name": "Band", "avatar": null, "verified": false},
    }]);
    let (status, _, _) = post_text(
        router.clone(),
        &format!("/v1/playlists/{id}/videos"),
        &video.to_string(),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the video is added");

    let request = Request::get("/user/playlists")
        .header(header::AUTHORIZATION, &token)
        .body(Body::empty())
        .expect("the request builds");
    let response = router.oneshot(request).await.expect("the request succeeds");
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()[header::CACHE_CONTROL],
        "private, no-store",
        "no shared cache may keep one user's playlists"
    );
    let bytes = to_bytes(response.into_body(), 4096)
        .await
        .expect("the body reads");
    let list: Value = serde_json::from_slice(&bytes).expect("the body is JSON");
    let thumbnail = list[0]["thumbnail"].as_str().expect("a thumbnail");
    let base = ServerConfig::default().public_url.proxy_base();
    assert!(
        thumbnail.starts_with(&base),
        "the thumbnail is proxied: {thumbnail}"
    );
}

/// decisions-d: the 201st playlist is refused on the create and the
/// import route, as a Piped-shaped 400 naming the limit.
#[tokio::test]
#[ignore = "requires test database"]
async fn a_user_keeps_at_most_200_playlists() {
    let test_db = TestDb::new().await;
    let token = register(registration_app(&test_db), "alice").await;
    let user = test_db
        .db()
        .user_by_username("alice")
        .await
        .expect("the lookup succeeds")
        .expect("alice exists");
    sqlx::query(
        "INSERT INTO playlists (user_id, service, name) \
         SELECT $1, 'youtube', 'p' || n FROM generate_series(1, $2) AS n",
    )
    .bind(user.id)
    .bind(db::MAX_USER_PLAYLISTS)
    .execute(test_db.db().pool())
    .await
    .expect("the limit of playlists is stored directly");
    let limit = "You have reached the limit of 200 playlists.";
    for (path, body) in [
        (
            "/user/playlists/create",
            r#"{"name": "One more"}"#.to_owned(),
        ),
        (
            "/import/playlist",
            json!({"playlistName": "One more", "videoIds": [VIDEO_A]}).to_string(),
        ),
    ] {
        let (status, value) = post(registration_app(&test_db), path, &body, Some(&token)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{path} refuses the 201st");
        assert_eq!(value["error"], limit, "{path} names the limit");
    }
    let count = sqlx::query_scalar::<_, i64>("SELECT count(*) FROM playlists WHERE user_id = $1")
        .bind(user.id)
        .fetch_one(test_db.db().pool())
        .await
        .expect("count succeeds");
    assert_eq!(count, db::MAX_USER_PLAYLISTS, "nothing was added");
    test_db.drop_schema().await;
}
