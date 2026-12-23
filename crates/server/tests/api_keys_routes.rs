//! Route tests for per-user API keys: minting and management under
//! `/x/api-keys` (session token only), the `Authorization: Key <key>`
//! scheme on the authenticated API routes, and the per-key inbound rate
//! bucket. The responses without a database need no test database; the
//! rest use it and are marked ignored.

mod common;

use std::net::{IpAddr, SocketAddr};

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode, header};
use db::TestDb;
use serde_json::{Value, json};
use server::server_config::ServerConfig;
use tower::ServiceExt;

use common::accounts::{INVALID_SESSION, NOT_ENABLED, app, delete_text, get_json, post, register};

/// The 409 body text beyond the per-user key cap.
const TOO_MANY_KEYS: &str = "Too many API keys.";

/// A router whose database allows new registrations.
fn db_app(test_db: &TestDb) -> Router {
    let mut config = ServerConfig::default();
    config.accounts.registration_enabled = true;
    app(&config, Some(test_db.db().clone()))
}

/// Registers a user and mints one API key, returning the session token
/// and the full key.
async fn create_key(router: &Router, username: &str, name: &str) -> (String, String) {
    let token = register(router.clone(), username).await;
    let body = json!({"name": name}).to_string();
    let (status, value) = post(
        router.clone(),
        "/x/api-keys",
        &body,
        Some(&format!("Bearer {token}")),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "the key is created");
    (
        token,
        value["key"]
            .as_str()
            .expect("the full key is returned")
            .to_string(),
    )
}

#[tokio::test]
async fn key_management_is_absent_without_a_database() {
    let router = app(&ServerConfig::default(), None);
    let (status, body) = get_json(router.clone(), "/x/api-keys", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "no database, no keys route");
    assert_eq!(body["error"], NOT_ENABLED, "the 404 says so");
    let body = json!({"name": "phone"}).to_string();
    let (status, _) = post(router, "/x/api-keys", &body, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "and no key minting");
}

#[tokio::test]
#[ignore = "requires test database"]
async fn created_key_is_returned_once_and_listed_without_secret() {
    let test_db = TestDb::new().await;
    let router = db_app(&test_db);
    let (token, key) = create_key(&router, "alice", "phone").await;

    assert!(key.starts_with("rpk_"), "the key carries its prefix: {key}");
    assert_eq!(key.len(), 4 + 64, "the key is rpk_ plus 32 hex bytes");

    // The list shows the key without its secret.
    let (status, list) = get_json(
        router.clone(),
        "/x/api-keys",
        Some(&format!("Bearer {token}")),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the list answers");
    let entries = list.as_array().expect("the list is an array");
    assert_eq!(entries.len(), 1, "the new key is listed");
    let entry = &entries[0];
    assert_eq!(entry["name"], "phone", "the name round-trips");
    assert_eq!(entry["prefix"], &key[..8], "the prefix is the key head");
    assert!(
        entry["createdAt"].is_number(),
        "the creation time is a number"
    );
    assert!(entry["lastUsedAt"].is_null(), "a fresh key was never used");
    let raw = serde_json::to_string(&list).expect("the list serializes");
    assert!(!raw.contains(&key), "the list never carries the secret");

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn key_authenticates_api_and_revoke_revokes_it() {
    let test_db = TestDb::new().await;
    let router = db_app(&test_db);
    let (token, key) = create_key(&router, "alice", "libretube").await;

    // The key authenticates where a token does.
    let (status, body) = get_json(
        router.clone(),
        "/subscriptions",
        Some(&format!("Key {key}")),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the key authenticates");
    assert!(body.is_array(), "the subscriptions list answers");
    // The scheme name is case-insensitive.
    let (status, _) = get_json(
        router.clone(),
        "/subscriptions",
        Some(&format!("kEy  {key}  ")),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the scheme is case-insensitive");

    // An unknown key is a 401 like an unknown token.
    let fake = format!("rpk_{}", "0".repeat(64));
    let (status, body) = get_json(
        router.clone(),
        "/subscriptions",
        Some(&format!("Key {fake}")),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "an unknown key is refused"
    );
    assert_eq!(body["error"], INVALID_SESSION, "the session-ID answer");

    // Revoke: 204, then the key no longer authenticates.
    let (status, _, _) = delete_text(
        router.clone(),
        "/x/api-keys/1",
        "",
        Some(&format!("Bearer {token}")),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "the revocation succeeds");
    let (status, _) = get_json(
        router.clone(),
        "/subscriptions",
        Some(&format!("Key {key}")),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "the revoked key is refused"
    );

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn keys_cannot_manage_keys_or_the_account_itself() {
    let test_db = TestDb::new().await;
    let router = db_app(&test_db);
    let (_token, key) = create_key(&router, "alice", "client").await;
    let auth = format!("Key {key}");

    // Key management needs a login session, not a key.
    let (status, _) = get_json(router.clone(), "/x/api-keys", Some(&auth)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "a key cannot list keys");
    let body = json!({"name": "sub-key"}).to_string();
    let (status, _) = post(router.clone(), "/x/api-keys", &body, Some(&auth)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "a key cannot mint keys");
    let (status, _, _) = delete_text(router.clone(), "/x/api-keys/1", "", Some(&auth)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "a key cannot revoke keys");

    // Account-management routes refuse keys too.
    let (status, _) = post(router.clone(), "/logout", "{}", Some(&auth)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "a key cannot log out");
    let body = json!({"password": "correct horse battery"}).to_string();
    let (status, _) = post(router.clone(), "/user/delete", &body, Some(&auth)).await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "a key cannot delete the account"
    );
    let (status, _, _) =
        delete_text(router.clone(), "/v1/account/delete", &body, Some(&auth)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "nor via the ltsync route");

    // The key still works for normal authenticated requests.
    let (status, _) = get_json(router.clone(), "/subscriptions", Some(&auth)).await;
    assert_eq!(status, StatusCode::OK, "the key still authenticates");

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn revoking_another_users_key_is_not_found() {
    let test_db = TestDb::new().await;
    let router = db_app(&test_db);
    let (_alice, key) = create_key(&router, "alice", "alice-key").await;
    let bob = register(router.clone(), "bob").await;

    let (status, _, _) = delete_text(
        router.clone(),
        "/x/api-keys/1",
        "",
        Some(&format!("Bearer {bob}")),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "bob does not see alice's key"
    );
    let (status, _) = get_json(
        router.clone(),
        "/subscriptions",
        Some(&format!("Key {key}")),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "alice's key is untouched");
    let (status, list) = get_json(
        router.clone(),
        "/x/api-keys",
        Some(&format!("Bearer {bob}")),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "bob lists his own keys");
    assert!(
        list.as_array().is_some_and(|entries| entries.is_empty()),
        "and has none"
    );

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn key_creation_stops_at_the_cap() {
    let test_db = TestDb::new().await;
    let router = db_app(&test_db);
    let token = register(router.clone(), "alice").await;
    for n in 0..20 {
        let body = json!({"name": format!("key-{n}")}).to_string();
        let (status, _) = post(
            router.clone(),
            "/x/api-keys",
            &body,
            Some(&format!("Bearer {token}")),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "key {n} is created");
    }
    let body = json!({"name": "too-many"}).to_string();
    let (status, value) = post(
        router.clone(),
        "/x/api-keys",
        &body,
        Some(&format!("Bearer {token}")),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "the 21st key is refused");
    assert_eq!(value["error"], TOO_MANY_KEYS, "the 409 says why");

    test_db.drop_schema().await;
}

/// API keys get their own inbound buckets: two keys do not share one,
/// and a key does not consume the client address bucket.
#[tokio::test]
#[ignore = "requires test database"]
async fn api_keys_have_their_own_rate_buckets() {
    // A tight general bucket (2 per client, 1 per second) makes bucket
    // exhaustion visible after a handful of immediate requests.
    let test_db = TestDb::new().await;
    let mut config = ServerConfig::default();
    config.accounts.registration_enabled = true;
    config.limits.enabled = true;
    config.limits.general_per_second = 1;
    config.limits.general_burst = 2;
    config.limits.trust_forwarded_for = true;
    let router = app(&config, Some(test_db.db().clone()));

    // Two keys for alice, minted from two addresses so neither address
    // bucket is the one emptied below.
    let token = register_from(&router, "alice", "10.0.0.1").await;
    let key_a = mint_from(&router, &token, "a", "10.0.0.2").await;
    let key_b = mint_from(&router, &token, "b", "10.0.0.3").await;

    // Empty the plain address bucket of 10.0.0.4.
    assert_eq!(
        limited_get(&router, "/config", None, "10.0.0.4").await,
        StatusCode::OK,
        "the first plain request passes"
    );
    assert_eq!(
        limited_get(&router, "/config", None, "10.0.0.4").await,
        StatusCode::OK,
        "the second fits the burst"
    );
    assert_eq!(
        limited_get(&router, "/config", None, "10.0.0.4").await,
        StatusCode::TOO_MANY_REQUESTS,
        "the third is limited"
    );

    // The same address with a key is not limited: the key has its own
    // bucket, and the key requests did not consume the address bucket.
    let key_auth = format!("Key {key_a}");
    assert_eq!(
        limited_get(&router, "/config", Some(&key_auth), "10.0.0.4").await,
        StatusCode::OK,
        "a key passes where the address is exhausted"
    );
    // Key A's own bucket runs out (1 already spent, burst of 2).
    let mut saw_limit = false;
    for _ in 0..6 {
        if limited_get(&router, "/config", Some(&key_auth), "10.0.0.4").await
            == StatusCode::TOO_MANY_REQUESTS
        {
            saw_limit = true;
            break;
        }
    }
    assert!(saw_limit, "key A runs out of its own bucket");

    // Key B is unaffected, and so is the untouched 10.0.0.5 address:
    // keys are separate from each other and from the address buckets.
    assert_eq!(
        limited_get(
            &router,
            "/config",
            Some(&format!("Key {key_b}")),
            "10.0.0.4"
        )
        .await,
        StatusCode::OK,
        "key B has its own bucket"
    );
    assert_eq!(
        limited_get(&router, "/config", None, "10.0.0.5").await,
        StatusCode::OK,
        "a fresh address is unaffected"
    );
    assert_eq!(
        limited_get(&router, "/config", Some(&key_auth), "10.0.0.5").await,
        StatusCode::TOO_MANY_REQUESTS,
        "key A is still limited regardless of the address"
    );

    test_db.drop_schema().await;
}

/// Sends a GET through the local proxy peer with the raw
/// `Authorization` value (when not `None`) and an `X-Forwarded-For`
/// address, returning only the status: the bucket tests look at 429
/// versus everything else.
async fn limited_get(router: &Router, path: &str, auth: Option<&str>, client: &str) -> StatusCode {
    let response = send(router, "GET", path, Body::empty(), auth, client).await;
    response.status()
}

/// The test proxy peer (loopback, so `X-Forwarded-For` counts with the
/// trusted setting of this test's config).
fn proxy_peer() -> SocketAddr {
    SocketAddr::new(IpAddr::from([127, 0, 0, 1]), 443)
}

/// One request through the fake proxy: explicit peer and forwarded
/// address, optional raw `Authorization` value.
async fn send(
    router: &Router,
    method: &str,
    path: &str,
    body: Body,
    auth: Option<&str>,
    client: &str,
) -> axum::http::Response<Body> {
    let mut builder = Request::builder()
        .method(method)
        .uri(path)
        .header(header::HOST, "localhost")
        .header(header::HeaderName::from_static("x-forwarded-for"), client);
    if let Some(auth) = auth {
        builder = builder.header(header::AUTHORIZATION, auth);
    }
    let mut request = builder.body(body).expect("the request builds");
    request.extensions_mut().insert(ConnectInfo(proxy_peer()));
    router
        .clone()
        .oneshot(request)
        .await
        .expect("the request succeeds")
}

/// Registers over an explicit client address (the plain helpers send no
/// peer at all, which would collapse them into one shared bucket).
async fn register_from(router: &Router, username: &str, client: &str) -> String {
    let body = json!({"username": username, "password": "correct horse battery"});
    let value = json_post(router, "/register", &body, None, client).await;
    value["token"]
        .as_str()
        .unwrap_or_else(|| panic!("the register answer carries a token: {value}"))
        .to_string()
}

/// Mints a key over an explicit client address and returns the full key.
async fn mint_from(router: &Router, token: &str, name: &str, client: &str) -> String {
    let body = json!({"name": name});
    let value = json_post(
        router,
        "/x/api-keys",
        &body,
        Some(&format!("Bearer {token}")),
        client,
    )
    .await;
    value
        .get("key")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("the mint answer carries the key: {value}"))
        .to_string()
}

/// A JSON POST over an explicit client address; returns the parsed body.
async fn json_post(
    router: &Router,
    path: &str,
    body: &Value,
    auth: Option<&str>,
    client: &str,
) -> Value {
    let response = send(
        router,
        "POST",
        path,
        Body::from(body.to_string()),
        auth,
        client,
    )
    .await;
    assert_eq!(
        response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok()),
        Some("application/json"),
        "the answer is JSON"
    );
    let bytes = to_bytes(response.into_body(), 64 * 1024)
        .await
        .expect("the body reads");
    serde_json::from_slice(&bytes).expect("the body is JSON")
}

/// A made-up key gets no bucket of its own: before, any `Authorization:
/// Key <random>` header escaped the address limit.
#[tokio::test]
#[ignore = "requires test database"]
async fn made_up_keys_count_against_the_address() {
    let test_db = TestDb::new().await;
    let mut config = ServerConfig::default();
    config.limits.enabled = true;
    config.limits.general_per_second = 1;
    config.limits.general_burst = 2;
    config.limits.trust_forwarded_for = true;
    let router = app(&config, Some(test_db.db().clone()));
    for _ in 0..2 {
        assert_eq!(
            limited_get(&router, "/config", None, "10.0.0.9").await,
            StatusCode::OK
        );
    }
    for n in 0..3 {
        let fake = format!("Key rpk_made_up_{n}");
        assert_eq!(
            limited_get(&router, "/config", Some(&fake), "10.0.0.9").await,
            StatusCode::TOO_MANY_REQUESTS,
            "a fresh made-up key is still limited by its address"
        );
    }
    test_db.drop_schema().await;
}
