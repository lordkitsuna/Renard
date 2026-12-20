//! Route tests for the web UI's own-playlist management (2026-12-06):
//! `/ui/playlists` (list and create), the watch page's "Save to playlist"
//! form (`/ui/playlists/add`, htmx and plain), the local playlist page
//! with its owner forms (edit, delete, remove), and their sign-in, origin
//! and CSRF checks.

mod common;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Request, StatusCode, header};
use db::TestDb;
use relay::RelayConfig;
use server::app::app_with_database;
use server::server_config::ServerConfig;
use tower::ServiceExt;

use common::accounts::register;
use common::{StubExtractor, WATCHABLE_TITLE, WATCHABLE_VIDEO};

const ORIGIN: &str = "http://localhost";

/// One request to the router: an optional `Origin`, `rp_session` cookie and
/// `HX-Request` header, a form body. Returns status, headers and body text.
async fn send(
    router: &Router,
    method: &str,
    path: &str,
    (origin, cookie, htmx): (Option<&str>, Option<&str>, bool),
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
    if htmx {
        builder = builder.header("HX-Request", "true");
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
    let bytes = to_bytes(response.into_body(), 256 * 1024)
        .await
        .expect("the body reads");
    (
        status,
        headers,
        String::from_utf8_lossy(&bytes).into_owned(),
    )
}

async fn get(router: &Router, path: &str, cookie: Option<&str>) -> (StatusCode, HeaderMap, String) {
    send(router, "GET", path, (None, cookie, false), "").await
}

async fn post(
    router: &Router,
    path: &str,
    cookie: &str,
    body: &str,
) -> (StatusCode, HeaderMap, String) {
    send(
        router,
        "POST",
        path,
        (Some(ORIGIN), Some(cookie), false),
        body,
    )
    .await
}

fn location(headers: &HeaderMap) -> String {
    headers
        .get(header::LOCATION)
        .expect("a redirect target")
        .to_str()
        .expect("the target is text")
        .to_owned()
}

/// The CSRF token the web UI computes for a session token.
fn csrf_of(token: &str) -> String {
    let digest = auth::hash_token(&format!("rustpiped-csrf-v1:{token}"));
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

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

/// Registers `name`, signs in through the web form, and returns the
/// session cookie and its CSRF token.
async fn signed_in(router: &Router, name: &str) -> (String, String) {
    register(router.clone(), name).await;
    let login = format!("username={name}&password=correct+horse+battery");
    let (status, headers, _) = send(
        router,
        "POST",
        "/ui/login",
        (Some(ORIGIN), None, false),
        &login,
    )
    .await;
    assert_eq!(status, StatusCode::SEE_OTHER, "the login redirects");
    let cookie = headers
        .get(header::SET_COOKIE)
        .expect("the cookie is set")
        .to_str()
        .expect("the cookie is text");
    let pair = cookie.split(';').next().expect("the name and value");
    let (_, token) = pair.split_once('=').expect("the cookie name and value");
    (
        format!("rp_session={}", token.trim()),
        csrf_of(token.trim()),
    )
}

/// Creates a playlist through the list page form and returns its page path.
async fn create(router: &Router, cookie: &str, csrf: &str, name: &str) -> String {
    let (status, headers, _) = post(
        router,
        "/ui/playlists",
        cookie,
        &format!("name={name}&csrf={csrf}"),
    )
    .await;
    assert_eq!(status, StatusCode::SEE_OTHER, "the create redirects");
    let target = location(&headers);
    assert!(target.starts_with("/ui/playlist/"), "{target}");
    target
}

#[tokio::test]
#[ignore = "requires test database"]
async fn signed_out_visitors_are_sent_to_sign_in() {
    let test_db = TestDb::new().await;
    let router = db_app(&test_db);
    let (status, headers, _) = get(&router, "/ui/playlists", None).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(location(&headers), "/ui/login?next=/ui/playlists");
    let (status, _, body) = get(&router, &format!("/ui/watch?v={WATCHABLE_VIDEO}"), None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains(WATCHABLE_TITLE));
    assert!(
        !body.contains("save-to-playlist"),
        "no save form signed out"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn create_list_and_reject_an_empty_name() {
    let test_db = TestDb::new().await;
    let router = db_app(&test_db);
    let (cookie, csrf) = signed_in(&router, "alice").await;

    let (status, _, body) = get(&router, "/ui/playlists", Some(&cookie)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("No playlists yet."));
    assert!(
        body.contains(r#"href="/ui/playlists""#),
        "the nav links the list"
    );

    let page = create(&router, &cookie, &csrf, "Road+trip").await;
    let (status, _, body) = get(&router, "/ui/playlists", Some(&cookie)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("Road trip"));
    assert!(body.contains(&format!(r#"href="{page}""#)));

    let (status, _, body) = post(
        &router,
        "/ui/playlists",
        &cookie,
        &format!("name=+++&csrf={csrf}"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("Give the playlist a name"), "{body}");
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn forms_need_the_origin_and_the_csrf_token() {
    let test_db = TestDb::new().await;
    let router = db_app(&test_db);
    let (cookie, csrf) = signed_in(&router, "alice").await;
    let (status, _, _) = post(&router, "/ui/playlists", &cookie, "name=x").await;
    assert_eq!(status, StatusCode::FORBIDDEN, "no CSRF token");
    let (status, _, _) = post(&router, "/ui/playlists", &cookie, "name=x&csrf=00").await;
    assert_eq!(status, StatusCode::FORBIDDEN, "wrong CSRF token");
    let (status, _, _) = send(
        &router,
        "POST",
        "/ui/playlists",
        (Some("https://evil.example"), Some(&cookie), false),
        &format!("name=x&csrf={csrf}"),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "cross-site");
    let (_, _, body) = get(&router, "/ui/playlists", Some(&cookie)).await;
    assert!(body.contains("No playlists yet."), "nothing was created");
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn save_from_the_watch_page_then_manage_the_playlist() {
    let test_db = TestDb::new().await;
    let router = db_app(&test_db);
    let (cookie, csrf) = signed_in(&router, "alice").await;
    let watch = format!("/ui/watch?v={WATCHABLE_VIDEO}");

    // Without playlists the save form asks for a name.
    let (status, _, body) = get(&router, &watch, Some(&cookie)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("save-to-playlist"), "the save form shows");
    assert!(body.contains(r#"name="new_name""#));

    // htmx: create-and-save answers with the form fragment and the outcome.
    let form = format!("v={WATCHABLE_VIDEO}&new_name=Later&csrf={csrf}");
    let (status, _, body) = send(
        &router,
        "POST",
        "/ui/playlists/add",
        (Some(ORIGIN), Some(&cookie), true),
        &form,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("Saved to"), "{body}");
    assert!(body.contains("Later"));
    assert!(!body.contains("<html"), "a fragment, not a page");
    assert!(body.contains("<select"), "now the playlist is offered");

    // The list page knows it; take its id from there.
    let (_, _, list) = get(&router, "/ui/playlists", Some(&cookie)).await;
    let start = list.find("href=\"/ui/playlist/").expect("a playlist link") + 6;
    let page = &list[start..start + "/ui/playlist/".len() + 36];
    let id = &page["/ui/playlist/".len()..];

    // Plain post: back to the video.
    let form = format!("v={WATCHABLE_VIDEO}&playlist={id}&csrf={csrf}");
    let (status, headers, _) = post(&router, "/ui/playlists/add", &cookie, &form).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(location(&headers), watch);

    // The page lists both entries with the owner's forms.
    let (status, _, body) = get(&router, page, Some(&cookie)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("Later"));
    assert!(body.contains("2 videos"), "{body}");
    assert!(
        body.contains(WATCHABLE_TITLE),
        "the snapshot title is shown"
    );
    assert!(body.contains(&format!("/ui/watch?v={WATCHABLE_VIDEO}&amp;list={id}")));
    assert!(body.contains(&format!("{page}/edit")));
    assert!(body.contains(&format!("{page}/remove")));

    // Rename and describe.
    let (status, headers, _) = post(
        &router,
        &format!("{page}/edit"),
        &cookie,
        &format!("name=Watch+later&description=Weekend+list&csrf={csrf}"),
    )
    .await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(location(&headers), page);
    let (_, _, body) = get(&router, page, Some(&cookie)).await;
    assert!(body.contains("Watch later"));
    assert!(body.contains("Weekend list"));

    // A stale remove (wrong video at that position) changes nothing.
    let (status, _, body) = post(
        &router,
        &format!("{page}/remove"),
        &cookie,
        &format!("position=0&v=otherVideo1&csrf={csrf}"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("no longer there"), "{body}");
    assert!(body.contains("2 videos"));

    // Remove the first entry.
    let (status, _, _) = post(
        &router,
        &format!("{page}/remove"),
        &cookie,
        &format!("position=0&v={WATCHABLE_VIDEO}&csrf={csrf}"),
    )
    .await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    let (_, _, body) = get(&router, page, Some(&cookie)).await;
    assert!(body.contains("1 video"), "{body}");
    assert!(!body.contains("1 videos"), "one video is singular: {body}");

    // Delete needs the confirmation box.
    let (status, _, body) = post(
        &router,
        &format!("{page}/delete"),
        &cookie,
        &format!("csrf={csrf}"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("Tick the box"));
    let (status, headers, _) = post(
        &router,
        &format!("{page}/delete"),
        &cookie,
        &format!("confirm=1&csrf={csrf}"),
    )
    .await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(location(&headers), "/ui/playlists");
    let (status, _, _) = get(&router, page, Some(&cookie)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn others_see_the_playlist_but_cannot_change_it() {
    let test_db = TestDb::new().await;
    let router = db_app(&test_db);
    let (alice, alice_csrf) = signed_in(&router, "alice").await;
    let page = create(&router, &alice, &alice_csrf, "Shared").await;

    // A visitor (signed out) sees it, without owner forms.
    let (status, _, body) = get(&router, &page, None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("Shared"));
    assert!(body.contains("by alice"));
    assert!(!body.contains("/edit"));

    // Bob cannot rename or delete it.
    let (bob, bob_csrf) = signed_in(&router, "bob").await;
    let (_, _, body) = get(&router, &page, Some(&bob)).await;
    assert!(!body.contains("/delete"), "no owner forms for bob");
    let (status, _, _) = post(
        &router,
        &format!("{page}/edit"),
        &bob,
        &format!("name=Mine&description=&csrf={bob_csrf}"),
    )
    .await;
    assert_ne!(status, StatusCode::SEE_OTHER, "the rename is refused");
    let (status, _, _) = post(
        &router,
        &format!("{page}/delete"),
        &bob,
        &format!("confirm=1&csrf={bob_csrf}"),
    )
    .await;
    assert_ne!(status, StatusCode::SEE_OTHER, "the delete is refused");
    let (status, _, body) = get(&router, &page, None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("Shared"), "unchanged");

    // A malformed id on an owner form is a 404.
    let (status, _, _) = post(
        &router,
        "/ui/playlist/not-a-uuid/delete",
        &alice,
        &format!("confirm=1&csrf={alice_csrf}"),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    test_db.drop_schema().await;
}
