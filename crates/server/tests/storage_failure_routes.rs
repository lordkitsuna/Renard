//! Answers while the account database does not answer (decisions-d): a
//! 503, never the answer of a signed-out caller (a 401, the sign-in page)
//! or default preferences. The database is a pool whose server refuses
//! every connection, so these tests need no test database.

mod common;

use std::time::Duration;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use common::StubExtractor;
use relay::RelayConfig;
use server::app::app_with_database;
use server::server_config::ServerConfig;
use sqlx::postgres::PgPoolOptions;
use tower::ServiceExt;

/// A well-formed session token (64 hex characters) that is never stored.
const TOKEN: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

/// A database whose every query fails: nothing listens on port 1.
fn dead_database() -> db::Db {
    let pool = PgPoolOptions::new()
        .acquire_timeout(Duration::from_secs(2))
        .connect_lazy("postgres://renard@127.0.0.1:1/renard")
        .expect("the URL parses");
    db::Db::from_pool(pool)
}

/// The app over the dead database; `login_required` turns the gate on.
fn app(login_required: bool) -> Router {
    let mut config = ServerConfig::default();
    config.accounts.login_required = login_required;
    app_with_database(
        &config,
        StubExtractor,
        RelayConfig::default(),
        Some(dead_database()),
    )
}

/// GETs `path` with the given header and returns the status, the
/// content type and the body text.
async fn get(
    router: Router,
    path: &str,
    header: Option<(header::HeaderName, String)>,
) -> (StatusCode, String, String) {
    let mut builder = Request::builder().uri(path);
    if let Some((name, value)) = header {
        builder = builder.header(name, value);
    }
    let request = builder.body(Body::empty()).expect("the request builds");
    let response = router.oneshot(request).await.expect("the request succeeds");
    let status = response.status();
    let content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    let bytes = to_bytes(response.into_body(), 1 << 20)
        .await
        .expect("the body reads");
    (
        status,
        content_type,
        String::from_utf8_lossy(&bytes).into_owned(),
    )
}

fn bearer() -> Option<(header::HeaderName, String)> {
    Some((header::AUTHORIZATION, TOKEN.to_owned()))
}

fn cookie() -> Option<(header::HeaderName, String)> {
    Some((header::COOKIE, format!("rp_session={TOKEN}")))
}

#[tokio::test]
async fn a_failed_token_lookup_is_a_503() {
    for path in ["/user/playlists", "/x/preferences", "/feed"] {
        let (status, _, body) = get(app(false), path, bearer()).await;
        assert_eq!(
            status,
            StatusCode::SERVICE_UNAVAILABLE,
            "{path}: not a 401 or 500: {body}"
        );
        assert!(
            body.contains("temporarily unavailable"),
            "{path} says why: {body}"
        );
    }
}

#[tokio::test]
async fn a_failed_web_session_lookup_is_the_503_page() {
    for path in ["/ui/", "/ui/feed", "/ui/settings", "/ui/search?q=x"] {
        let (status, content_type, body) = get(app(false), path, cookie()).await;
        assert_eq!(
            status,
            StatusCode::SERVICE_UNAVAILABLE,
            "{path}: not the sign-in redirect or a signed-out page"
        );
        assert!(
            content_type.starts_with("text/html"),
            "{path} is a page: {content_type}"
        );
        assert!(body.contains("Temporarily unavailable"), "{path}: {body}");
    }
    let (status, _, _) = get(app(false), "/ui/session", cookie()).await;
    assert_eq!(
        status,
        StatusCode::SERVICE_UNAVAILABLE,
        "the session route is not a 401"
    );
}

#[tokio::test]
async fn without_a_credential_nothing_changes() {
    let (status, _, _) = get(app(false), "/ui/feed", None).await;
    assert_eq!(
        status,
        StatusCode::SEE_OTHER,
        "no cookie: the sign-in redirect, no lookup"
    );
    let (status, _, _) = get(app(false), "/user/playlists", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "no token: the 401");
    let (status, _, _) = get(app(true), "/x/preferences", None).await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "the gate refuses a request without a credential as before"
    );
}

#[tokio::test]
async fn the_login_gate_answers_503_when_it_cannot_check() {
    let (status, _, body) = get(app(true), "/x/preferences", bearer()).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    let value: serde_json::Value = serde_json::from_str(&body).expect("a JSON body");
    assert_eq!(value["code"], "unavailable", "the /x/ code");
    let (status, _, _) = get(app(true), "/user/playlists", bearer()).await;
    assert_eq!(
        status,
        StatusCode::SERVICE_UNAVAILABLE,
        "a Piped route behind the gate"
    );
    let (status, content_type, _) = get(app(true), "/ui/feed", cookie()).await;
    assert_eq!(
        status,
        StatusCode::SERVICE_UNAVAILABLE,
        "a page is not sent to sign in"
    );
    assert!(content_type.starts_with("text/html"), "{content_type}");
    let (status, _, _) = get(
        app(true),
        "/x/preferences",
        Some((header::AUTHORIZATION, format!("Key {TOKEN}"))),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::SERVICE_UNAVAILABLE,
        "an API key that cannot be checked"
    );
}
