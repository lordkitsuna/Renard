//! Route tests for the admin overview (admin-metrics-1): `/ui/admin` and
//! `GET /x/admin/overview` show the instance figures to admins only (404
//! for other accounts and visitors; the page sends visitors to sign in),
//! and the settings page links the overview for admins.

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

async fn send(
    router: &Router,
    method: &str,
    path: &str,
    headers: &[(header::HeaderName, String)],
    body: &str,
) -> (StatusCode, HeaderMap, String) {
    let mut builder = Request::builder()
        .method(method)
        .uri(path)
        .header(header::HOST, "localhost")
        .header(header::ORIGIN, "http://localhost")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
    for (name, value) in headers {
        builder = builder.header(name, value);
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
    let out = response.headers().clone();
    let bytes = to_bytes(response.into_body(), 512 * 1024)
        .await
        .expect("body reads");
    (status, out, String::from_utf8_lossy(&bytes).into_owned())
}

fn db_app(test_db: &TestDb) -> Router {
    let mut config = ServerConfig::default();
    config.accounts.registration_enabled = true;
    app_with_database(
        &config,
        common::StubExtractor,
        RelayConfig::default(),
        Some(test_db.db().clone()),
    )
}

/// Registers `name` (an admin when `admin`): its bearer token and its web
/// session cookie.
async fn account(router: &Router, test_db: &TestDb, name: &str, admin: bool) -> (String, String) {
    let token = register(router.clone(), name).await;
    if admin {
        sqlx::query("UPDATE users SET is_admin = true WHERE username = $1")
            .bind(name)
            .execute(test_db.db().pool())
            .await
            .expect("made admin");
    }
    let login = format!("username={name}&password=correct+horse+battery");
    let (status, headers, _) = send(router, "POST", "/ui/login", &[], &login).await;
    assert_eq!(status, StatusCode::SEE_OTHER, "the login redirects");
    let cookie = headers[header::SET_COOKIE].to_str().expect("text");
    let pair = cookie.split(';').next().expect("pair").to_owned();
    (token, pair)
}

#[tokio::test]
#[ignore = "requires test database"]
async fn only_admins_see_the_overview() {
    let test_db = TestDb::new().await;
    let router = db_app(&test_db);
    let (user_token, user_cookie) = account(&router, &test_db, "alice", false).await;
    let (admin_token, admin_cookie) = account(&router, &test_db, "root", true).await;

    // Visitors.
    let (status, headers, _) = send(&router, "GET", "/ui/admin", &[], "").await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(headers[header::LOCATION], "/ui/login?next=/ui/admin");
    let (status, _, _) = send(&router, "GET", "/x/admin/overview", &[], "").await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // A plain account: not found either way.
    let (status, _, page) = send(
        &router,
        "GET",
        "/ui/admin",
        &[(header::COOKIE, user_cookie.clone())],
        "",
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(!page.contains("Instance overview"));
    let bearer = (header::AUTHORIZATION, user_token);
    let (status, _, _) = send(&router, "GET", "/x/admin/overview", &[bearer], "").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (_, _, settings) = send(
        &router,
        "GET",
        "/ui/settings",
        &[(header::COOKIE, user_cookie)],
        "",
    )
    .await;
    assert!(
        !settings.contains("/ui/admin"),
        "no link for plain accounts"
    );

    // The admin: the page, the JSON (bearer and cookie), the link.
    let (status, _, page) = send(
        &router,
        "GET",
        "/ui/admin",
        &[(header::COOKIE, admin_cookie.clone())],
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(page.contains("Instance overview"));
    assert!(page.contains("Accounts"));
    let (status, headers, body) = send(
        &router,
        "GET",
        "/x/admin/overview",
        &[(header::AUTHORIZATION, admin_token)],
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(headers[header::CACHE_CONTROL], "no-store");
    let value: serde_json::Value = serde_json::from_str(&body).expect("JSON");
    assert_eq!(value["counts"]["users"], 2);
    assert!(value["uptimeSecs"].is_u64());
    let (status, _, _) = send(
        &router,
        "GET",
        "/x/admin/overview",
        &[(header::COOKIE, admin_cookie.clone())],
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the web session works too");
    let (_, _, settings) = send(
        &router,
        "GET",
        "/ui/settings",
        &[(header::COOKIE, admin_cookie)],
        "",
    )
    .await;
    assert!(
        settings.contains(r#"href="/ui/admin""#),
        "admins get the link"
    );
    test_db.drop_schema().await;
}
