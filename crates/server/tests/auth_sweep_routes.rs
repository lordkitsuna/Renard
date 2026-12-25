//! Security audit 12-14: every route that reads or changes account data
//! refuses a caller without valid credentials (none, an unknown session
//! token, an unknown API key), even when it names another user's real
//! playlist, and leaves that user's data untouched.

mod common;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use db::TestDb;
use serde_json::json;
use server::server_config::ServerConfig;
use tower::ServiceExt;

use common::accounts::{app, get_json, post, register};

/// A router whose database allows new registrations.
fn db_app(test_db: &TestDb) -> Router {
    let mut config = ServerConfig::default();
    config.accounts.registration_enabled = true;
    app(&config, Some(test_db.db().clone()))
}

/// Sends one request and returns the status and the body text.
async fn send(
    router: Router,
    method: &str,
    path: &str,
    body: &str,
    authorization: Option<&str>,
) -> (StatusCode, String) {
    let mut builder = Request::builder()
        .method(method)
        .uri(path)
        .header(header::HOST, "localhost")
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(value) = authorization {
        builder = builder.header(header::AUTHORIZATION, value);
    }
    let request = builder
        .body(Body::from(body.to_owned()))
        .expect("the request builds");
    let response = router.oneshot(request).await.expect("the request succeeds");
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1024 * 1024)
        .await
        .expect("the body reads");
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

/// The account routes, with `{pl}` standing for the victim's playlist id.
const ROUTES: &[(&str, &str, &str)] = &[
    ("POST", "/logout", ""),
    (
        "POST",
        "/user/delete",
        r#"{"password":"correct horse battery"}"#,
    ),
    (
        "POST",
        "/subscribe",
        r#"{"channelId":"UCuAXFkgsw1L7xaCfnd5JJOw"}"#,
    ),
    (
        "POST",
        "/unsubscribe",
        r#"{"channelId":"UCuAXFkgsw1L7xaCfnd5JJOw"}"#,
    ),
    ("GET", "/subscribed?channelId=UCuAXFkgsw1L7xaCfnd5JJOw", ""),
    ("GET", "/subscriptions", ""),
    ("GET", "/feed", ""),
    ("GET", "/feed?authToken=0000", ""),
    ("GET", "/feed/rss?authToken=0000", ""),
    ("POST", "/import", r#"["UCuAXFkgsw1L7xaCfnd5JJOw"]"#),
    ("POST", "/import/playlist", r#"{"playlistId":"PLx"}"#),
    ("GET", "/user/playlists", ""),
    ("POST", "/user/playlists/create", r#"{"name":"x"}"#),
    (
        "POST",
        "/user/playlists/rename",
        r#"{"playlistId":"{pl}","newName":"pwned"}"#,
    ),
    ("POST", "/user/playlists/delete", r#"{"playlistId":"{pl}"}"#),
    (
        "PATCH",
        "/user/playlists/description",
        r#"{"playlistId":"{pl}","description":"pwned"}"#,
    ),
    (
        "POST",
        "/user/playlists/add",
        r#"{"playlistId":"{pl}","videoId":"dQw4w9WgXcQ"}"#,
    ),
    (
        "POST",
        "/user/playlists/remove",
        r#"{"playlistId":"{pl}","index":0}"#,
    ),
    ("POST", "/user/playlists/clear", r#"{"playlistId":"{pl}"}"#),
    ("GET", "/x/feed", ""),
    ("GET", "/x/feed/items?ids=dQw4w9WgXcQ", ""),
    ("GET", "/x/live", ""),
    ("GET", "/x/subscriptions", ""),
    (
        "DELETE",
        "/x/subscriptions/youtube/UCuAXFkgsw1L7xaCfnd5JJOw",
        "",
    ),
    ("POST", "/x/import/twitch", r#"{"logins":["x"]}"#),
    ("POST", "/x/import/subscriptions", ""),
    ("GET", "/x/export/subscriptions", ""),
    ("GET", "/x/history", ""),
    ("POST", "/x/history", r#"{"videoId":"dQw4w9WgXcQ"}"#),
    ("DELETE", "/x/history", ""),
    ("GET", "/x/history/dQw4w9WgXcQ", ""),
    ("DELETE", "/x/history/dQw4w9WgXcQ", ""),
    ("GET", "/x/history/settings", ""),
    ("PUT", "/x/history/settings", r#"{"enabled":false}"#),
    ("GET", "/x/preferences", ""),
    ("GET", "/x/app/v1/me", ""),
    ("GET", "/x/app/v1/feed", ""),
    ("GET", "/x/app/v1/sessions", ""),
    ("GET", "/x/app/v1/watch/dQw4w9WgXcQ", ""),
    ("POST", "/x/app/v1/progress", "{\"entries\":[]}"),
    (
        "DELETE",
        "/x/app/v1/sessions/00000000-0000-0000-0000-000000000000",
        "",
    ),
    ("PATCH", "/x/preferences", r#"{"theme":"dark"}"#),
    ("GET", "/x/playlist-prefs", ""),
    ("PUT", "/x/playlist-prefs/{pl}", r#"{"remember":true}"#),
    ("DELETE", "/x/playlist-prefs/{pl}", ""),
    ("GET", "/x/api-keys", ""),
    ("POST", "/x/api-keys", r#"{"name":"x"}"#),
    ("DELETE", "/x/api-keys/1", ""),
    ("GET", "/x/admin/overview", ""),
    ("GET", "/x/youtube/cookies", ""),
    ("PUT", "/x/youtube/cookies", ""),
    ("DELETE", "/x/youtube/cookies", ""),
    ("POST", "/x/youtube/cookies/test", ""),
    ("POST", "/x/twitch/link/start", ""),
    (
        "GET",
        "/x/twitch/link/00000000-0000-0000-0000-000000000000",
        "",
    ),
    ("GET", "/x/app/v1/progress/twitch/2233445566", ""),
    ("GET", "/x/twitch/session", ""),
    ("PUT", "/x/twitch/session", r#"{"token":"x"}"#),
    ("DELETE", "/x/twitch/session", ""),
    ("GET", "/x/twitch/account", ""),
    ("DELETE", "/x/twitch/account", ""),
    (
        "POST",
        "/x/chat/twitch/somebody/send",
        r#"{"message":"hi"}"#,
    ),
    ("DELETE", "/v1/account/delete", ""),
    ("GET", "/v1/subscriptions", ""),
    (
        "POST",
        "/v1/subscriptions",
        r#"{"channelId":"UCuAXFkgsw1L7xaCfnd5JJOw"}"#,
    ),
    ("GET", "/v1/subscriptions/UCuAXFkgsw1L7xaCfnd5JJOw", ""),
    ("DELETE", "/v1/subscriptions/UCuAXFkgsw1L7xaCfnd5JJOw", ""),
    ("GET", "/v1/subscriptions/groups", ""),
    ("POST", "/v1/subscriptions/groups", r#"{"title":"x"}"#),
    ("GET", "/v1/playlists", ""),
    ("POST", "/v1/playlists", r#"{"name":"x"}"#),
    ("GET", "/v1/playlists/{pl}", ""),
    ("PATCH", "/v1/playlists/{pl}", r#"{"name":"pwned"}"#),
    ("DELETE", "/v1/playlists/{pl}", ""),
    (
        "POST",
        "/v1/playlists/{pl}/videos",
        r#"{"videoId":"dQw4w9WgXcQ"}"#,
    ),
    ("DELETE", "/v1/playlists/{pl}/videos/dQw4w9WgXcQ", ""),
    ("GET", "/v1/watch_history", ""),
    ("DELETE", "/v1/watch_history", ""),
    ("GET", "/v1/playlist_bookmarks", ""),
];

#[tokio::test]
#[ignore = "requires test database"]
async fn account_routes_refuse_callers_without_valid_credentials() {
    let test_db = TestDb::new().await;
    let router = db_app(&test_db);
    let victim = register(router.clone(), "victim").await;
    let bearer = format!("Bearer {victim}");
    let (status, created) = post(
        router.clone(),
        "/user/playlists/create",
        &json!({"name": "private list"}).to_string(),
        Some(&bearer),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the victim's playlist is created");
    let playlist = created["playlistId"]
        .as_str()
        .expect("the playlist id is returned")
        .to_owned();

    let credentials = [
        None,
        Some(format!("Bearer {}", "0".repeat(64))),
        Some(format!("Key rpk_{}", "0".repeat(64))),
    ];
    for (method, path, body) in ROUTES {
        let path = path.replace("{pl}", &playlist);
        let body = body.replace("{pl}", &playlist);
        // A fresh router per route, so the inbound rate limit never
        // answers in place of the route's own check.
        let router = db_app(&test_db);
        for authorization in &credentials {
            let (status, text) = send(
                router.clone(),
                method,
                &path,
                &body,
                authorization.as_deref(),
            )
            .await;
            // A refusal is any client error (Piped answers some missing
            // tokens with 400); a success or a server error is a finding.
            assert!(
                status.is_client_error() && status != StatusCode::TOO_MANY_REQUESTS,
                "{method} {path} with {:?} must refuse, got {status}: {text}",
                authorization.as_deref().map(|value| &value[..6])
            );
            assert!(
                !text.contains("private list") && !text.contains(&playlist),
                "{method} {path}: the refusal carries none of the victim's data: {text}"
            );
        }
    }

    // A signed-in attacker (session token or API key) fares no better on
    // the routes that name the victim's playlist.
    let attacker = register(router.clone(), "attacker").await;
    let (status, minted) = post(
        router.clone(),
        "/x/api-keys",
        &json!({"name": "probe"}).to_string(),
        Some(&format!("Bearer {attacker}")),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "the attacker's key is minted");
    let attacker_key = minted["key"].as_str().expect("the key").to_owned();
    for (method, path, body) in ROUTES {
        if !path.contains("{pl}") && !body.contains("{pl}") {
            continue;
        }
        let path = path.replace("{pl}", &playlist);
        let body = body.replace("{pl}", &playlist);
        let router = db_app(&test_db);
        for authorization in [format!("Bearer {attacker}"), format!("Key {attacker_key}")] {
            let (status, text) =
                send(router.clone(), method, &path, &body, Some(&authorization)).await;
            let own_pref_route = path.starts_with("/x/playlist-prefs/");
            assert!(
                (status.is_client_error() && status != StatusCode::TOO_MANY_REQUESTS)
                    || (own_pref_route && status.is_success()),
                "{method} {path} as another user must refuse, got {status}: {text}"
            );
            assert!(
                !text.contains("private list"),
                "{method} {path}: nothing of the victim's playlist leaks: {text}"
            );
        }
    }

    // The victim's playlist is still there, unchanged and empty.
    let (status, list) = get_json(db_app(&test_db), "/user/playlists", Some(&bearer)).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "the victim can still list playlists"
    );
    let names: Vec<&str> = list
        .as_array()
        .expect("a list")
        .iter()
        .filter_map(|item| item["name"].as_str())
        .collect();
    assert_eq!(
        names,
        ["private list"],
        "nothing was renamed, added or deleted"
    );
    assert_eq!(list[0]["videos"], 0, "no video was added to it: {list}");
    test_db.drop_schema().await;
}
