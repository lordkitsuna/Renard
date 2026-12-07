//! Route tests for subscription groups in the web UI (2026-12-06): the
//! groups page (list, create), a group's page (rename, channel checklist,
//! delete), the feed's group chooser and `?sgroup=`, ownership, and the
//! sign-in, origin and CSRF checks. Groups made here are the same rows the
//! LibreTube `/v1` routes see.

mod common;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Request, StatusCode, header};
use db::TestDb;
use relay::RelayConfig;
use server::app::app_with_database;
use server::server_config::ServerConfig;
use tower::ServiceExt;

use common::StubExtractor;
use common::accounts::register;

const ORIGIN: &str = "http://localhost";
const GROUPS: &str = "/ui/subscriptions/groups";

async fn send(
    router: &Router,
    method: &str,
    path: &str,
    cookie: Option<&str>,
    body: &str,
) -> (StatusCode, HeaderMap, String) {
    let mut builder = Request::builder()
        .method(method)
        .uri(path)
        .header(header::HOST, "localhost")
        .header(header::ORIGIN, ORIGIN)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
    if let Some(cookie) = cookie {
        builder = builder.header(header::COOKIE, cookie);
    }
    let response = router
        .clone()
        .oneshot(
            builder
                .body(Body::from(body.to_owned()))
                .expect("request builds"),
        )
        .await
        .expect("request succeeds");
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = to_bytes(response.into_body(), 512 * 1024)
        .await
        .expect("body reads");
    (
        status,
        headers,
        String::from_utf8_lossy(&bytes).into_owned(),
    )
}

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

/// Registers and signs in `name`, subscribed to `channels` on YouTube:
/// the cookie and the CSRF token.
async fn signed_in(
    router: &Router,
    test_db: &TestDb,
    name: &str,
    channels: &[&str],
) -> (String, String) {
    register(router.clone(), name).await;
    let user = test_db
        .db()
        .user_by_username(name)
        .await
        .expect("lookup")
        .expect("the user exists")
        .id;
    for channel in channels {
        test_db
            .db()
            .subscribe(user, "youtube", channel)
            .await
            .expect("subscribe");
    }
    let login = format!("username={name}&password=correct+horse+battery");
    let (status, headers, _) = send(router, "POST", "/ui/login", None, &login).await;
    assert_eq!(status, StatusCode::SEE_OTHER, "the login redirects");
    let cookie = headers[header::SET_COOKIE].to_str().expect("cookie text");
    let pair = cookie.split(';').next().expect("name and value");
    let (_, token) = pair.split_once('=').expect("name=value");
    (
        format!("rp_session={}", token.trim()),
        csrf_of(token.trim()),
    )
}

/// Creates a group through the page form; its page path.
async fn create(router: &Router, cookie: &str, csrf: &str, title: &str) -> String {
    let (status, headers, _) = send(
        router,
        "POST",
        GROUPS,
        Some(cookie),
        &format!("title={title}&csrf={csrf}"),
    )
    .await;
    assert_eq!(status, StatusCode::SEE_OTHER, "the create redirects");
    headers[header::LOCATION].to_str().expect("text").to_owned()
}

#[tokio::test]
#[ignore = "requires test database"]
async fn signed_out_visitors_are_sent_to_sign_in() {
    let test_db = TestDb::new().await;
    let router = db_app(&test_db);
    let (status, headers, _) = send(&router, "GET", GROUPS, None, "").await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(
        headers[header::LOCATION],
        "/ui/login?next=/ui/subscriptions/groups"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn create_pick_channels_and_filter_the_feed() {
    let test_db = TestDb::new().await;
    let router = db_app(&test_db);
    let (cookie, csrf) = signed_in(
        &router,
        &test_db,
        "alice",
        &["UCaaaaaaaaaaaaaaaaaaaaaa", "UCbbbbbbbbbbbbbbbbbbbbbb"],
    )
    .await;

    let (_, _, page) = send(&router, "GET", "/ui/subscriptions", Some(&cookie), "").await;
    assert!(
        page.contains(r#"href="/ui/subscriptions/groups""#),
        "linked from subscriptions"
    );
    let (status, _, page) = send(&router, "GET", GROUPS, Some(&cookie), "").await;
    assert_eq!(status, StatusCode::OK);
    assert!(page.contains("No groups yet."));

    let (_, _, page) = send(
        &router,
        "POST",
        GROUPS,
        Some(&cookie),
        &format!("title=+++&csrf={csrf}"),
    )
    .await;
    assert!(page.contains("Give the group a name"), "{page}");

    let group = create(&router, &cookie, &csrf, "Music").await;
    assert!(group.starts_with("/ui/subscriptions/groups/"), "{group}");
    let id = &group["/ui/subscriptions/groups/".len()..];
    let (status, _, page) = send(&router, "GET", &group, Some(&cookie), "").await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        page.contains("UCaaaaaaaaaaaaaaaaaaaaaa"),
        "the checklist lists subscriptions"
    );
    assert!(!page.contains(" checked"), "nothing picked yet");

    // A channel the user does not follow is ignored.
    let (_, _, page) = send(
        &router,
        "POST",
        &format!("{group}/channels"),
        Some(&cookie),
        &format!("c=UCbbbbbbbbbbbbbbbbbbbbbb&c=UCnotsubscribedxxxxxxxxx&csrf={csrf}"),
    )
    .await;
    assert!(page.contains("Channels saved."), "{page}");
    assert!(
        page.contains(r#"value="UCbbbbbbbbbbbbbbbbbbbbbb" checked"#),
        "{page}"
    );
    assert!(!page.contains("UCnotsubscribed"));

    // The LibreTube /v1 view sees the same group.
    let user = test_db
        .db()
        .user_by_username("alice")
        .await
        .expect("lookup")
        .expect("user")
        .id;
    let groups = test_db
        .db()
        .list_groups_with_channels(user)
        .await
        .expect("groups");
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].title, "Music");
    assert_eq!(groups[0].channel_ids, ["UCbbbbbbbbbbbbbbbbbbbbbb"]);

    // The feed offers the group and keeps it in its links.
    let (status, _, feed) = send(&router, "GET", "/ui/feed", Some(&cookie), "").await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        feed.contains(&format!(r#"href="/ui/feed?sgroup={id}">Music"#)),
        "{feed}"
    );
    let (status, _, feed) = send(
        &router,
        "GET",
        &format!("/ui/feed?sgroup={id}"),
        Some(&cookie),
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        feed.contains(&format!(r#"class="active" href="/ui/feed?sgroup={id}""#)),
        "{feed}"
    );
    assert!(
        feed.contains(&format!("hide_watched=1&amp;sgroup={id}")),
        "toolbar keeps it"
    );

    // Rename, then delete (only when confirmed).
    let (_, _, page) = send(
        &router,
        "POST",
        &format!("{group}/rename"),
        Some(&cookie),
        &format!("title=Songs&csrf={csrf}"),
    )
    .await;
    assert!(page.contains("Group renamed."));
    assert!(page.contains("Songs"));
    let (_, _, page) = send(
        &router,
        "POST",
        &format!("{group}/delete"),
        Some(&cookie),
        &format!("csrf={csrf}"),
    )
    .await;
    assert!(page.contains("Tick the box"));
    let (_, _, page) = send(
        &router,
        "POST",
        &format!("{group}/delete"),
        Some(&cookie),
        &format!("confirm=1&csrf={csrf}"),
    )
    .await;
    assert!(page.contains("Group deleted."), "{page}");
    let (status, _, _) = send(&router, "GET", &group, Some(&cookie), "").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn other_users_groups_are_not_found() {
    let test_db = TestDb::new().await;
    let router = db_app(&test_db);
    let (alice, alice_csrf) = signed_in(&router, &test_db, "alice", &[]).await;
    let group = create(&router, &alice, &alice_csrf, "Mine").await;
    let id = &group["/ui/subscriptions/groups/".len()..];
    let (bob, bob_csrf) = signed_in(&router, &test_db, "bob", &[]).await;
    let (status, _, _) = send(&router, "GET", &group, Some(&bob), "").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _, _) = send(
        &router,
        "POST",
        &format!("{group}/delete"),
        Some(&bob),
        &format!("confirm=1&csrf={bob_csrf}"),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    // Bob's feed ignores alice's group id.
    let (status, _, feed) = send(
        &router,
        "GET",
        &format!("/ui/feed?sgroup={id}"),
        Some(&bob),
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(!feed.contains("sgroup="), "{feed}");
    // Still there for alice.
    let (status, _, _) = send(&router, "GET", &group, Some(&alice), "").await;
    assert_eq!(status, StatusCode::OK);
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn posts_need_the_csrf_token() {
    let test_db = TestDb::new().await;
    let router = db_app(&test_db);
    let (cookie, _) = signed_in(&router, &test_db, "alice", &[]).await;
    let (status, _, _) = send(&router, "POST", GROUPS, Some(&cookie), "title=x").await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (_, _, page) = send(&router, "GET", GROUPS, Some(&cookie), "").await;
    assert!(page.contains("No groups yet."));
    test_db.drop_schema().await;
}
