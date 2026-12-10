//! Route tests for the preferences (prefs-1): the settings section and its
//! form, the player's partial `POST /ui/prefs`, the CSRF check, and
//! `GET`/`PATCH /x/preferences` for API clients — all over one stored
//! object per user.

mod common;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Request, StatusCode, header};
use db::TestDb;
use relay::RelayConfig;
use serde_json::{Value, json};
use server::app::app_with_database;
use server::server_config::ServerConfig;
use tower::ServiceExt;

use common::accounts::{post, register};
use common::{StubExtractor, WATCHABLE_VIDEO};

const CORRECT_LOGIN: &str = "username=alice&password=correct+horse+battery";
const INVALID_CSRF: &str = "Invalid CSRF token.";

/// Sends a form-encoded request to the router with the given `Origin` and
/// `rp_session` cookie (when not `None`) and returns the status, the
/// response headers and the body text.
async fn send(
    router: &Router,
    method: &str,
    path: &str,
    origin: Option<&str>,
    cookie: Option<&str>,
    body: &str,
) -> (StatusCode, HeaderMap, String) {
    let mut builder = Request::builder()
        .method(method)
        .uri(path)
        .header(header::HOST, "localhost")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
    if let Some(origin) = origin {
        builder = builder.header(header::ORIGIN, origin);
    }
    if let Some(cookie) = cookie {
        builder = builder.header(header::COOKIE, cookie);
    }
    let request = builder
        .body(Body::from(body.to_string()))
        .expect("the request builds");
    let response = router
        .clone()
        .oneshot(request)
        .await
        .expect("the request succeeds");
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = to_bytes(response.into_body(), 64 * 1024)
        .await
        .expect("the body reads");
    (
        status,
        headers,
        String::from_utf8_lossy(&bytes).into_owned(),
    )
}

/// The token from the `rp_session` `Set-Cookie` on the response.
fn set_cookie_token(headers: &HeaderMap) -> String {
    let cookie = headers
        .get(header::SET_COOKIE)
        .expect("the cookie is set")
        .to_str()
        .expect("the cookie is text");
    let pair = cookie
        .split(';')
        .next()
        .expect("the name and value precede the attributes");
    let (_, token) = pair.split_once('=').expect("the cookie name and value");
    token.trim().to_string()
}

/// The CSRF token the web UI computes for a session token: the hex of
/// `sha256("rustpiped-csrf-v1:" + token)` (like the other web tests).
fn csrf_of(token: &str) -> String {
    let digest = auth::hash_token(&format!("rustpiped-csrf-v1:{token}"));
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        hex.push_str(&format!("{byte:02x}"));
    }
    hex
}

/// The web-UI login POST seen under `localhost`, returning the session
/// token from the cookie.
async fn ui_login(router: &Router) -> String {
    let (status, headers, _body) = send(
        router,
        "POST",
        "/ui/login",
        Some("http://localhost"),
        None,
        CORRECT_LOGIN,
    )
    .await;
    assert_eq!(status, StatusCode::SEE_OTHER, "the login redirects");
    set_cookie_token(&headers)
}

/// A registration-enabled router backed by the test database.
fn db_app(test_db: &TestDb) -> Router {
    let mut config = ServerConfig::default();
    config.accounts.registration_enabled = true;
    app_with_database(
        &config,
        StubExtractor,
        RelayConfig::default(),
        Some(test_db.db().clone()),
    )
}

/// Registers alice, signs her in through the web form and returns the API
/// token, the session cookie and the CSRF token.
async fn signed_in(router: &Router) -> (String, String, String) {
    let api_token = register(router.clone(), "alice").await;
    let token = ui_login(router).await;
    (api_token, format!("rp_session={token}"), csrf_of(&token))
}

/// A JSON request with a bearer token; the status and the parsed body.
async fn api(
    router: &Router,
    method: &str,
    token: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder()
        .method(method)
        .uri("/x/preferences")
        .header(header::AUTHORIZATION, token);
    let body = match body {
        Some(body) => {
            builder = builder.header(header::CONTENT_TYPE, "application/json");
            Body::from(body.to_string())
        }
        None => Body::empty(),
    };
    let response = router
        .clone()
        .oneshot(builder.body(body).expect("the request builds"))
        .await
        .expect("the request succeeds");
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 64 * 1024)
        .await
        .expect("the body reads");
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

#[tokio::test]
#[ignore = "requires test database"]
async fn settings_form_player_post_and_api_share_one_object() {
    let test_db = TestDb::new().await;
    let router = db_app(&test_db);
    let (api_token, cookie, csrf) = signed_in(&router).await;

    let (status, prefs) = api(&router, "GET", &api_token, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        prefs["theme"], "system",
        "defaults before anything is saved"
    );

    let (status, _, body) = send(&router, "GET", "/ui/settings", None, Some(&cookie), "").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("<h2>Preferences</h2>"), "{body}");

    let form = format!(
        "csrf={csrf}&quality=1080&codec=vp9&bufferSeconds=30&subtitles=en&theme=dark\
         &feedView=channel&autoplayNext=on&collapseComments=on"
    );
    let (status, _, body) = send(
        &router,
        "POST",
        "/ui/settings/preferences",
        Some("http://localhost"),
        Some(&cookie),
        &form,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("Preferences saved."), "{body}");
    assert!(body.contains(r#"<option value="1080" selected>"#), "{body}");

    // The player changes one key; the rest stays.
    let (status, _, _) = send(
        &router,
        "POST",
        "/ui/prefs",
        Some("http://localhost"),
        Some(&cookie),
        &format!("csrf={csrf}&quality=480"),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _, _) = send(
        &router,
        "POST",
        "/ui/prefs",
        Some("http://localhost"),
        Some(&cookie),
        &format!("csrf={csrf}&theme=light"),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "the player may not change the theme"
    );

    let (_, prefs) = api(&router, "GET", &api_token, None).await;
    assert_eq!(
        prefs,
        json!({
            "quality": 480, "codec": "vp9", "bufferSeconds": 30, "subtitles": "en",
            "autoplayNext": true, "theme": "dark", "feedHideWatched": false,
            "feedView": "channel", "collapseComments": true,
            "collapseDescription": false, "collapseRelated": false
        })
    );

    let (status, prefs) = api(
        &router,
        "PATCH",
        &api_token,
        Some(json!({"theme": "light"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(prefs["theme"], "light");
    assert_eq!(prefs["quality"], 480);
    let (status, _) = api(&router, "PATCH", &api_token, Some(json!({"quality": 1000}))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (_, prefs) = api(&router, "GET", &api_token, None).await;
    assert_eq!(prefs["quality"], 480, "a rejected update changes nothing");

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn preference_posts_need_csrf_and_a_session() {
    let test_db = TestDb::new().await;
    let router = db_app(&test_db);
    let (api_token, cookie, _csrf) = signed_in(&router).await;
    for path in ["/ui/settings/preferences", "/ui/prefs"] {
        let (status, _, body) = send(
            &router,
            "POST",
            path,
            Some("http://localhost"),
            Some(&cookie),
            "csrf=wrong&quality=480",
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{path}");
        assert!(body.contains(INVALID_CSRF), "{path}: {body}");
    }
    let (_, prefs) = api(&router, "GET", &api_token, None).await;
    assert_eq!(prefs["quality"], Value::Null, "nothing was saved");
    let (status, _) = api(&router, "GET", "not-a-token", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    test_db.drop_schema().await;
}

/// The stored preferences shape the pages (prefs-2): the theme on every
/// page, a bare feed visit going to the preferred view with the plain view
/// still reachable, and collapsed watch-page sections.
#[tokio::test]
#[ignore = "requires test database"]
async fn pages_apply_the_stored_preferences() {
    let test_db = TestDb::new().await;
    let router = db_app(&test_db);
    let (api_token, cookie, _csrf) = signed_in(&router).await;

    let (status, _, body) = send(&router, "GET", "/ui/feed", None, Some(&cookie), "").await;
    assert_eq!(status, StatusCode::OK, "no redirect on the defaults");
    assert!(body.contains(r#"<html lang="en">"#), "no fixed theme yet");
    assert!(
        body.contains(r#"href="/ui/feed""#),
        "plain links unchanged: {body}"
    );

    let (status, _) = api(
        &router,
        "PATCH",
        &api_token,
        Some(json!({
            "theme": "dark", "feedView": "channel", "feedHideWatched": true,
            "collapseComments": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, headers, _) = send(&router, "GET", "/ui/feed", None, Some(&cookie), "").await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(
        headers
            .get(header::LOCATION)
            .and_then(|value| value.to_str().ok()),
        Some("/ui/feed?group=channel&hide_watched=1")
    );
    let (status, _, body) = send(
        &router,
        "GET",
        "/ui/feed?group=channel&hide_watched=1",
        None,
        Some(&cookie),
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        body.contains(r#"<html lang="en" data-theme="dark">"#),
        "{body}"
    );
    let (status, _, body) = send(
        &router,
        "GET",
        "/ui/feed?group=newest",
        None,
        Some(&cookie),
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the plain view stays reachable");
    assert!(body.contains(r#"class="feed""#), "{body}");

    let (status, _, body) = send(
        &router,
        "GET",
        &format!("/ui/watch?v={WATCHABLE_VIDEO}"),
        None,
        Some(&cookie),
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(
        body.contains(r#"<details class="watch-collapsed"><summary>Comments</summary>"#),
        "{body}"
    );
    test_db.drop_schema().await;
}

/// "Autoplay next" in a local playlist goes to the playlist's next video
/// (with the list kept); the last one falls back to a related video or
/// nothing, never back into the list.
#[tokio::test]
#[ignore = "requires test database"]
async fn autoplay_next_follows_a_local_playlist() {
    let test_db = TestDb::new().await;
    let router = db_app(&test_db);
    let (api_token, cookie, _csrf) = signed_in(&router).await;
    let (status, created) = post(
        router.clone(),
        "/user/playlists/create",
        r#"{"name": "Mix"}"#,
        Some(&api_token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let list = created["playlistId"]
        .as_str()
        .expect("a playlist id")
        .to_owned();
    for video in [WATCHABLE_VIDEO, "aBcDeFgHiJk"] {
        let body = json!({"playlistId": list, "videoId": video}).to_string();
        let (status, value) = post(
            router.clone(),
            "/user/playlists/add",
            &body,
            Some(&api_token),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{value}");
    }

    let (status, _, body) = send(
        &router,
        "GET",
        &format!("/ui/watch?v={WATCHABLE_VIDEO}&list={list}"),
        None,
        Some(&cookie),
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(
        body.contains(&format!(
            r#"data-next-url="/ui/watch?v=aBcDeFgHiJk&amp;list={list}""#
        )),
        "{body}"
    );
    assert!(body.contains("data-autoplay"), "{body}");
    test_db.drop_schema().await;
}
