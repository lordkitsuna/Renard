//! Shared helpers for the account-backed integration tests: building a router
//! with a test database, registering an account, and posting or fetching JSON.

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::Request;
use axum::http::StatusCode;
use axum::http::header;
use db::TestDb;
use relay::RelayConfig;
use serde_json::json;
use server::app::app_with_database;
use server::server_config::ServerConfig;
use tower::ServiceExt;

use super::StubExtractor;

/// The 404 body text when accounts are disabled (no database).
pub const NOT_ENABLED: &str = "Accounts are not enabled on this instance.";
/// The 400 body text for a malformed request.
pub const INVALID_REQUEST: &str = "Invalid request sent.";
/// The 401 body text for a missing or unknown session token.
pub const INVALID_SESSION: &str = "An invalid Session ID was provided.";

/// The router of the server with the given config and database.
pub fn app(config: &ServerConfig, database: Option<db::Db>) -> Router {
    app_with_database(
        config,
        reqwest::Client::new(),
        StubExtractor,
        RelayConfig::default(),
        database,
    )
}

/// A router whose database allows new registrations.
pub fn registration_app(test_db: &TestDb) -> Router {
    let mut config = ServerConfig::default();
    config.accounts.registration_enabled = true;
    app(&config, Some(test_db.db().clone()))
}

/// Sends a JSON POST to the router and returns the status and the parsed
/// body; `authorization` is sent as the raw `Authorization` header value.
pub async fn post(
    router: Router,
    path: &str,
    body: &str,
    authorization: Option<&str>,
) -> (StatusCode, serde_json::Value) {
    let mut builder = Request::builder()
        .method("POST")
        .uri(path)
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(token) = authorization {
        builder = builder.header(header::AUTHORIZATION, token);
    }
    let request = builder.body(body.to_string()).expect("the request builds");
    let response = router.oneshot(request).await.expect("the request succeeds");
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 4096)
        .await
        .expect("the body reads");
    let value: serde_json::Value = serde_json::from_slice(&bytes).expect("the body is JSON");
    (status, value)
}

/// Sends a JSON PATCH to the router and returns the status and the parsed
/// body; `authorization` is sent as the raw `Authorization` header value.
pub async fn patch(
    router: Router,
    path: &str,
    body: &str,
    authorization: Option<&str>,
) -> (StatusCode, serde_json::Value) {
    let mut builder = Request::builder()
        .method("PATCH")
        .uri(path)
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(token) = authorization {
        builder = builder.header(header::AUTHORIZATION, token);
    }
    let request = builder.body(body.to_string()).expect("the request builds");
    let response = router.oneshot(request).await.expect("the request succeeds");
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 4096)
        .await
        .expect("the body reads");
    let value: serde_json::Value = serde_json::from_slice(&bytes).expect("the body is JSON");
    (status, value)
}

/// Sends a JSON PUT to the router and returns the status and the parsed
/// body; `authorization` is sent as the raw `Authorization` header value.
pub async fn put(
    router: Router,
    path: &str,
    body: &str,
    authorization: Option<&str>,
) -> (StatusCode, serde_json::Value) {
    let mut builder = Request::builder()
        .method("PUT")
        .uri(path)
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(token) = authorization {
        builder = builder.header(header::AUTHORIZATION, token);
    }
    let request = builder.body(body.to_string()).expect("the request builds");
    let response = router.oneshot(request).await.expect("the request succeeds");
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 4096)
        .await
        .expect("the body reads");
    let value: serde_json::Value = serde_json::from_slice(&bytes).expect("the body is JSON");
    (status, value)
}

/// Sends a DELETE to the router and returns the status and the parsed JSON
/// body; `authorization` is sent as the raw `Authorization` header value.
pub async fn delete(
    router: Router,
    path: &str,
    authorization: Option<&str>,
) -> (StatusCode, serde_json::Value) {
    let mut builder = Request::builder().method("DELETE").uri(path);
    if let Some(token) = authorization {
        builder = builder.header(header::AUTHORIZATION, token);
    }
    let request = builder.body(Body::empty()).expect("the request builds");
    let response = router.oneshot(request).await.expect("the request succeeds");
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 4096)
        .await
        .expect("the body reads");
    let value: serde_json::Value = serde_json::from_slice(&bytes).expect("the body is JSON");
    (status, value)
}

/// Sends a GET to the router and returns the status and the parsed JSON body;
/// `authorization` is sent as the raw `Authorization` header value.
pub async fn get_json(
    router: Router,
    path: &str,
    authorization: Option<&str>,
) -> (StatusCode, serde_json::Value) {
    let mut builder = Request::builder().method("GET").uri(path);
    if let Some(token) = authorization {
        builder = builder.header(header::AUTHORIZATION, token);
    }
    let request = builder.body(Body::empty()).expect("the request builds");
    let response = router.oneshot(request).await.expect("the request succeeds");
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 4096)
        .await
        .expect("the body reads");
    let value: serde_json::Value = serde_json::from_slice(&bytes).expect("the body is JSON");
    (status, value)
}

/// The status, the raw body text and the response content type of a request
/// the JSON-parsing helpers above cannot serve (plain-text or empty bodies).
async fn raw_response(
    router: Router,
    request: Request<Body>,
) -> (StatusCode, String, Option<String>) {
    let response = router.oneshot(request).await.expect("the request succeeds");
    let status = response.status();
    let content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let bytes = to_bytes(response.into_body(), 4096)
        .await
        .expect("the body reads");
    let body = String::from_utf8_lossy(&bytes).into_owned();
    (status, body, content_type)
}

/// Sends a GET to the router and returns the status, the raw body text and
/// the response content type; `authorization` is sent as the raw
/// `Authorization` header value.
pub async fn get_text(
    router: Router,
    path: &str,
    authorization: Option<&str>,
) -> (StatusCode, String, Option<String>) {
    let mut builder = Request::builder().method("GET").uri(path);
    if let Some(token) = authorization {
        builder = builder.header(header::AUTHORIZATION, token);
    }
    let request = builder.body(Body::empty()).expect("the request builds");
    raw_response(router, request).await
}

/// Sends a POST to the router and returns the status, the raw body text and
/// the response content type; `authorization` is sent as the raw
/// `Authorization` header value.
pub async fn post_text(
    router: Router,
    path: &str,
    body: &str,
    authorization: Option<&str>,
) -> (StatusCode, String, Option<String>) {
    let mut builder = Request::builder()
        .method("POST")
        .uri(path)
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(token) = authorization {
        builder = builder.header(header::AUTHORIZATION, token);
    }
    let request = builder
        .body(Body::from(body.to_string()))
        .expect("the request builds");
    raw_response(router, request).await
}

/// Sends a PATCH to the router and returns the status, the raw body text and
/// the response content type; `authorization` is sent as the raw
/// `Authorization` header value.
pub async fn patch_text(
    router: Router,
    path: &str,
    body: &str,
    authorization: Option<&str>,
) -> (StatusCode, String, Option<String>) {
    let mut builder = Request::builder()
        .method("PATCH")
        .uri(path)
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(token) = authorization {
        builder = builder.header(header::AUTHORIZATION, token);
    }
    let request = builder
        .body(Body::from(body.to_string()))
        .expect("the request builds");
    raw_response(router, request).await
}

/// Sends a PUT to the router and returns the status, the raw body text and
/// the response content type; `authorization` is sent as the raw
/// `Authorization` header value.
pub async fn put_text(
    router: Router,
    path: &str,
    body: &str,
    authorization: Option<&str>,
) -> (StatusCode, String, Option<String>) {
    let mut builder = Request::builder()
        .method("PUT")
        .uri(path)
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(token) = authorization {
        builder = builder.header(header::AUTHORIZATION, token);
    }
    let request = builder
        .body(Body::from(body.to_string()))
        .expect("the request builds");
    raw_response(router, request).await
}

/// Sends a DELETE with an optional JSON body to the router and returns the
/// status, the raw body text and the response content type;
/// `authorization` is sent as the raw `Authorization` header value.
pub async fn delete_text(
    router: Router,
    path: &str,
    body: &str,
    authorization: Option<&str>,
) -> (StatusCode, String, Option<String>) {
    let mut builder = Request::builder().method("DELETE").uri(path);
    if let Some(token) = authorization {
        builder = builder.header(header::AUTHORIZATION, token);
    }
    let request = if body.is_empty() {
        builder.body(Body::empty()).expect("the request builds")
    } else {
        builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .expect("the request builds")
    };
    raw_response(router, request).await
}

/// Registers a new account on a registration-enabled router and returns the
/// session token.
pub async fn register(router: Router, username: &str) -> String {
    let body = json!({"username": username, "password": "correct horse battery"}).to_string();
    let (status, value) = post(router, "/register", &body, None).await;
    assert_eq!(status, StatusCode::OK, "registration succeeds");
    value["token"]
        .as_str()
        .expect("a token is returned")
        .to_string()
}
