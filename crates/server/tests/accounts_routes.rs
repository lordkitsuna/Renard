//! Route tests for the Piped-compatible account endpoints: registration,
//! login, logout and account deletion.

mod common;

use axum::Router;
use axum::body::to_bytes;
use axum::http::HeaderMap;
use axum::http::Request;
use axum::http::StatusCode;
use axum::http::header;
use common::StubExtractor;
use db::TestDb;
use relay::RelayConfig;
use serde_json::json;
use server::app::app_with_database;
use server::server_config::ServerConfig;
use tower::ServiceExt;

const NOT_ENABLED: &str = "Accounts are not enabled on this instance.";
const INVALID_REQUEST: &str = "Invalid request sent.";
const BAD_CREDENTIALS: &str = "The username or password you have entered is incorrect.";
const INVALID_SESSION: &str = "An invalid Session ID was provided.";

/// The router of the server with the given config and database.
fn app(config: &ServerConfig, database: Option<db::Db>) -> Router {
    app_with_database(config, StubExtractor, RelayConfig::default(), database)
}

/// A router whose database allows new registrations.
fn registration_app(test_db: &TestDb) -> Router {
    let mut config = ServerConfig::default();
    config.accounts.registration_enabled = true;
    app(&config, Some(test_db.db().clone()))
}

/// Sends a JSON POST to the router and returns the status and the parsed
/// body; `authorization` is sent as the raw `Authorization` header value.
async fn post(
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

/// Sends a JSON POST to the router and returns the status, the response
/// headers and the parsed body; `authorization` is sent as the raw
/// `Authorization` header value.
async fn post_with_headers(
    router: Router,
    path: &str,
    body: &str,
    authorization: Option<&str>,
) -> (StatusCode, HeaderMap, serde_json::Value) {
    let mut builder = Request::builder()
        .method("POST")
        .uri(path)
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(token) = authorization {
        builder = builder.header(header::AUTHORIZATION, token);
    }
    let request = builder.body(body.to_string()).expect("the request builds");
    let response = router.oneshot(request).await.expect("the request succeeds");
    let (parts, body) = response.into_parts();
    let status = parts.status;
    let bytes = to_bytes(body, 4096).await.expect("the body reads");
    let value: serde_json::Value = serde_json::from_slice(&bytes).expect("the body is JSON");
    (status, parts.headers, value)
}

#[tokio::test]
async fn account_routes_are_disabled_without_database() {
    let router = app(&ServerConfig::default(), None);
    for path in ["/register", "/login", "/logout", "/user/delete"] {
        let (status, value) = post(router.clone(), path, "{}", None).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{path} is a 404");
        assert_eq!(
            value["message"], NOT_ENABLED,
            "{path} says accounts are disabled"
        );
    }
}

#[tokio::test]
async fn account_routes_without_database_carry_the_text_in_both_fields() {
    let router = app(&ServerConfig::default(), None);
    for path in ["/register", "/login", "/logout", "/user/delete"] {
        let (status, value) = post(router.clone(), path, "{}", None).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{path} is a 404");
        assert_eq!(
            value["error"], NOT_ENABLED,
            "{path} error field carries the readable text"
        );
        assert_eq!(
            value["message"], NOT_ENABLED,
            "{path} message field carries the readable text"
        );
    }
}

#[tokio::test]
#[ignore = "requires test database"]
async fn register_creates_account_and_starts_session() {
    let test_db = TestDb::new().await;
    let router = registration_app(&test_db);
    let (status, value) = post(
        router,
        "/register",
        &json!({"username": "Alice", "password": "correct horse battery"}).to_string(),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "registration succeeds");
    let token = value["token"].as_str().expect("a token is returned");
    assert_eq!(token.len(), 64, "the token is 64 hex chars");
    let user = test_db
        .db()
        .user_by_username("alice")
        .await
        .expect("the lookup succeeds");
    assert!(user.is_some(), "the username is stored lowercased");
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn register_disabled_by_default() {
    let test_db = TestDb::new().await;
    let router = app(&ServerConfig::default(), Some(test_db.db().clone()));
    let body = json!({"username": "alice", "password": "correct horse battery"}).to_string();
    let (status, value) = post(router, "/register", &body, None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "registration is refused");
    assert_eq!(
        value["error"], "This instance has registrations disabled.",
        "the error field carries the same text"
    );
    assert_eq!(
        value["message"], "This instance has registrations disabled.",
        "the exact Piped message is returned"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn register_rejects_duplicate_username() {
    let test_db = TestDb::new().await;
    let body = json!({"username": "alice", "password": "correct horse battery"}).to_string();
    let (status, _value) = post(registration_app(&test_db), "/register", &body, None).await;
    assert_eq!(status, StatusCode::OK, "the first registration succeeds");
    let (status, value) = post(
        registration_app(&test_db),
        "/register",
        &json!({"username": "ALICE", "password": "correct horse battery"}).to_string(),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "the duplicate is refused");
    assert_eq!(
        value["message"], "The username you have used is already taken.",
        "the exact Piped message is returned"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn register_rejects_invalid_bodies() {
    let test_db = TestDb::new().await;
    let router = registration_app(&test_db);
    for body in [
        r#"{"password": "correct horse battery"}"#,
        r#"{"username": "alice", "password": "  "}"#,
        "not json",
    ] {
        let (status, value) = post(router.clone(), "/register", body, None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body} is a 400");
        assert_eq!(
            value["message"], INVALID_REQUEST,
            "{body} says the request is invalid"
        );
    }
    let (status, value) = post(
        router,
        "/register",
        r#"{"username": "alice", "password": "short"}"#,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "a short password is a 400");
    assert_eq!(
        value["message"], "password must be at least 8 characters",
        "the validation message is returned"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn login_returns_token() {
    let test_db = TestDb::new().await;
    let body = json!({"username": "Alice", "password": "correct horse battery"}).to_string();
    let (status, _value) = post(registration_app(&test_db), "/register", &body, None).await;
    assert_eq!(status, StatusCode::OK, "the account exists");
    let (status, value) = post(
        app(&ServerConfig::default(), Some(test_db.db().clone())),
        "/login",
        &json!({"username": "ALICE", "password": "correct horse battery"}).to_string(),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "login succeeds");
    let token = value["token"].as_str().expect("a token is returned");
    assert_eq!(token.len(), 64, "the token is 64 hex chars");
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn login_rejects_wrong_credentials() {
    let test_db = TestDb::new().await;
    let body = json!({"username": "alice", "password": "correct horse battery"}).to_string();
    let (status, _value) = post(registration_app(&test_db), "/register", &body, None).await;
    assert_eq!(status, StatusCode::OK, "the account exists");
    let router = app(&ServerConfig::default(), Some(test_db.db().clone()));
    for username in ["alice", "nobody"] {
        let (status, value) = post(
            router.clone(),
            "/login",
            &json!({"username": username, "password": "wrong horse battery"}).to_string(),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{username} is a 401");
        assert_eq!(
            value["error"], BAD_CREDENTIALS,
            "{username} error field carries the same text"
        );
        assert_eq!(
            value["message"], BAD_CREDENTIALS,
            "{username} says the credentials are incorrect"
        );
    }
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn logout_deletes_the_session() {
    let test_db = TestDb::new().await;
    let body = json!({"username": "alice", "password": "correct horse battery"}).to_string();
    let (status, value) = post(registration_app(&test_db), "/register", &body, None).await;
    assert_eq!(status, StatusCode::OK, "the account exists");
    let token = value["token"].as_str().expect("a token is returned");
    let (status, value) = post(
        app(&ServerConfig::default(), Some(test_db.db().clone())),
        "/logout",
        "",
        Some(token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "logout succeeds");
    assert_eq!(value["message"], "ok", "the Piped response is returned");
    let (status, value) = post(
        app(&ServerConfig::default(), Some(test_db.db().clone())),
        "/logout",
        "",
        Some(token),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "the session is gone");
    assert_eq!(
        value["message"], INVALID_SESSION,
        "the invalid-session message is returned"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn logout_rejects_missing_or_unknown_tokens() {
    let test_db = TestDb::new().await;
    let router = app(&ServerConfig::default(), Some(test_db.db().clone()));
    for authorization in [
        None,
        Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"),
    ] {
        let (status, value) = post(router.clone(), "/logout", "", authorization).await;
        assert_eq!(
            status,
            StatusCode::UNAUTHORIZED,
            "{authorization:?} is a 401"
        );
        assert_eq!(
            value["message"], INVALID_SESSION,
            "{authorization:?} says the session ID is invalid"
        );
    }
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn delete_user_deletes_the_account() {
    let test_db = TestDb::new().await;
    let body = json!({"username": "alice", "password": "correct horse battery"}).to_string();
    let (status, value) = post(registration_app(&test_db), "/register", &body, None).await;
    assert_eq!(status, StatusCode::OK, "the account exists");
    let token = value["token"].as_str().expect("a token is returned");
    let (status, value) = post(
        app(&ServerConfig::default(), Some(test_db.db().clone())),
        "/user/delete",
        r#"{"password": "correct horse battery"}"#,
        Some(token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "deletion succeeds");
    assert_eq!(value["username"], "alice", "the username is returned");
    let (status, _value) = post(
        app(&ServerConfig::default(), Some(test_db.db().clone())),
        "/login",
        &body,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "the account is gone");
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn delete_user_rejects_wrong_password() {
    let test_db = TestDb::new().await;
    let body = json!({"username": "alice", "password": "correct horse battery"}).to_string();
    let (status, value) = post(registration_app(&test_db), "/register", &body, None).await;
    assert_eq!(status, StatusCode::OK, "the account exists");
    let token = value["token"].as_str().expect("a token is returned");
    let (status, value) = post(
        app(&ServerConfig::default(), Some(test_db.db().clone())),
        "/user/delete",
        r#"{"password": "wrong horse battery"}"#,
        Some(token),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "deletion is refused");
    assert_eq!(
        value["message"], BAD_CREDENTIALS,
        "the credentials message is returned"
    );
    let user = test_db
        .db()
        .user_by_username("alice")
        .await
        .expect("the lookup succeeds");
    assert!(user.is_some(), "the account still exists");
    test_db.drop_schema().await;
}

/// sec-accounts: a stolen session cannot guess the account password
/// through /user/delete without end; the guesses count against the name's
/// login limit, and a limited request deletes nothing.
#[tokio::test]
#[ignore = "requires test database"]
async fn delete_user_password_guesses_are_limited() {
    let test_db = TestDb::new().await;
    let body = json!({"username": "alice", "password": "correct horse battery"}).to_string();
    let (status, value) = post(registration_app(&test_db), "/register", &body, None).await;
    assert_eq!(status, StatusCode::OK, "the account exists");
    let token = value["token"].as_str().expect("a token is returned");
    let router = app(&ServerConfig::default(), Some(test_db.db().clone()));
    for attempt in 1..=10 {
        let (status, _value) = post(
            router.clone(),
            "/user/delete",
            r#"{"password": "wrong horse battery"}"#,
            Some(token),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::UNAUTHORIZED,
            "wrong guess {attempt} is a 401"
        );
    }
    let (status, value) = post(
        router,
        "/user/delete",
        r#"{"password": "correct horse battery"}"#,
        Some(token),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::TOO_MANY_REQUESTS,
        "the eleventh try is limited, even with the right password"
    );
    assert_eq!(
        value["message"], LIMITED_MESSAGE,
        "the limit text is returned"
    );
    let user = test_db
        .db()
        .user_by_username("alice")
        .await
        .expect("the lookup succeeds");
    assert!(user.is_some(), "the account still exists");
    test_db.drop_schema().await;
}

const LIMITED_MESSAGE: &str = "Too many login attempts. Try again later.";

/// The body of a wrong login for the given username.
fn wrong_login(username: &str) -> String {
    json!({"username": username, "password": "wrong horse battery"}).to_string()
}

#[tokio::test]
#[ignore = "requires test database"]
async fn login_is_blocked_after_ten_failures_with_429_and_retry_after() {
    let test_db = TestDb::new().await;
    let body = json!({"username": "alice", "password": "correct horse battery"}).to_string();
    let (status, _value) = post(registration_app(&test_db), "/register", &body, None).await;
    assert_eq!(status, StatusCode::OK, "the account exists");
    let router = app(&ServerConfig::default(), Some(test_db.db().clone()));
    let failures = wrong_login("alice");
    for attempt in 1..=10 {
        let (status, value) = post(router.clone(), "/login", &failures, None).await;
        assert_eq!(
            status,
            StatusCode::UNAUTHORIZED,
            "failure {attempt} is a 401"
        );
        assert_eq!(
            value["error"], BAD_CREDENTIALS,
            "failure {attempt} keeps the usual text"
        );
    }
    let (status, headers, value) = post_with_headers(router, "/login", &failures, None).await;
    assert_eq!(
        status,
        StatusCode::TOO_MANY_REQUESTS,
        "the eleventh attempt is limited"
    );
    let retry_after = headers
        .get(header::RETRY_AFTER)
        .expect("the Retry-After header is present");
    let retry_after = retry_after
        .to_str()
        .expect("the header is text")
        .parse::<u64>()
        .expect("the header is a number");
    assert!(retry_after >= 1, "the retry time is at least one second");
    assert_eq!(
        value["error"], LIMITED_MESSAGE,
        "the error field carries the limit text"
    );
    assert_eq!(
        value["message"], LIMITED_MESSAGE,
        "the message field carries the limit text"
    );
    test_db.drop_schema().await;
}

/// fix-login-limit: guesses sent at once used to pass the check together
/// (each counted only after its password hash), so a burst got far more
/// than ten tries. Now each is counted as it is let through.
#[tokio::test]
#[ignore = "requires test database"]
async fn a_burst_of_parallel_guesses_gets_only_ten_tries() {
    let test_db = TestDb::new().await;
    let body = json!({"username": "alice", "password": "correct horse battery"}).to_string();
    let (status, _value) = post(registration_app(&test_db), "/register", &body, None).await;
    assert_eq!(status, StatusCode::OK, "the account exists");
    let router = app(&ServerConfig::default(), Some(test_db.db().clone()));
    let failures = wrong_login("alice");
    let guesses: Vec<_> = (0..30)
        .map(|_| {
            let router = router.clone();
            let failures = failures.clone();
            tokio::spawn(async move { post(router, "/login", &failures, None).await.0 })
        })
        .collect();
    let mut tried = 0;
    let mut limited = 0;
    for guess in guesses {
        match guess.await.expect("the guess ran") {
            StatusCode::UNAUTHORIZED => tried += 1,
            StatusCode::TOO_MANY_REQUESTS => limited += 1,
            other => panic!("unexpected status {other}"),
        }
    }
    assert_eq!(tried, 10, "exactly NAME_LIMIT guesses were checked");
    assert_eq!(limited, 20, "the rest were refused before any hashing");
    test_db.drop_schema().await;
}

/// A successful login does not count against the client's address.
#[tokio::test]
#[ignore = "requires test database"]
async fn successful_logins_do_not_use_up_the_address_limit() {
    let test_db = TestDb::new().await;
    let body = json!({"username": "alice", "password": "correct horse battery"}).to_string();
    let (status, _value) = post(registration_app(&test_db), "/register", &body, None).await;
    assert_eq!(status, StatusCode::OK, "the account exists");
    let router = app(&ServerConfig::default(), Some(test_db.db().clone()));
    // ADDR_LIMIT (crates/api/src/login_limit.rs) is 100.
    for number in 1..=105 {
        let (status, _value) = post(router.clone(), "/login", &body, None).await;
        assert_eq!(status, StatusCode::OK, "login {number} succeeds");
    }
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn login_correct_password_is_still_blocked_while_limited() {
    let test_db = TestDb::new().await;
    let body = json!({"username": "alice", "password": "correct horse battery"}).to_string();
    let (status, _value) = post(registration_app(&test_db), "/register", &body, None).await;
    assert_eq!(status, StatusCode::OK, "the account exists");
    let router = app(&ServerConfig::default(), Some(test_db.db().clone()));
    let failures = wrong_login("alice");
    for _ in 0..10 {
        let (status, _value) = post(router.clone(), "/login", &failures, None).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "the failures are 401s");
    }
    let correct = json!({"username": "alice", "password": "correct horse battery"}).to_string();
    let (status, _headers, value) = post_with_headers(router, "/login", &correct, None).await;
    assert_eq!(
        status,
        StatusCode::TOO_MANY_REQUESTS,
        "the correct password does not help while limited"
    );
    assert!(
        value.get("token").is_none(),
        "no token is issued while limited"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn login_success_clears_name_counter() {
    let test_db = TestDb::new().await;
    let correct = json!({"username": "alice", "password": "correct horse battery"}).to_string();
    let (status, _value) = post(registration_app(&test_db), "/register", &correct, None).await;
    assert_eq!(status, StatusCode::OK, "the account exists");
    let router = app(&ServerConfig::default(), Some(test_db.db().clone()));
    let failures = wrong_login("alice");
    for _ in 0..5 {
        let (status, _value) = post(router.clone(), "/login", &failures, None).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "the failures are 401s");
    }
    let (status, _value) = post(router.clone(), "/login", &correct, None).await;
    assert_eq!(status, StatusCode::OK, "the login succeeds");
    for attempt in 6..=15 {
        let (status, _value) = post(router.clone(), "/login", &failures, None).await;
        assert_eq!(
            status,
            StatusCode::UNAUTHORIZED,
            "failure {attempt} after the success is a 401, not a 429"
        );
    }
    let (status, _headers, _value) = post_with_headers(router, "/login", &failures, None).await;
    assert_eq!(
        status,
        StatusCode::TOO_MANY_REQUESTS,
        "the counter restarted at the success"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn login_unknown_account_counts_and_looks_the_same() {
    let test_db = TestDb::new().await;
    let router = app(&ServerConfig::default(), Some(test_db.db().clone()));
    let failures = wrong_login("nobody");
    for attempt in 1..=10 {
        let (status, value) = post(router.clone(), "/login", &failures, None).await;
        assert_eq!(
            status,
            StatusCode::UNAUTHORIZED,
            "failure {attempt} is a 401"
        );
        assert_eq!(
            value["error"], BAD_CREDENTIALS,
            "failure {attempt} is indistinguishable from a wrong password"
        );
        assert_eq!(
            value["message"], BAD_CREDENTIALS,
            "failure {attempt} is indistinguishable from a wrong password"
        );
    }
    let (status, _headers, _value) = post_with_headers(router, "/login", &failures, None).await;
    assert_eq!(
        status,
        StatusCode::TOO_MANY_REQUESTS,
        "unknown names count towards the name limit"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn login_name_limit_is_case_insensitive_and_per_account() {
    let test_db = TestDb::new().await;
    let body = json!({"username": "alice", "password": "correct horse battery"}).to_string();
    let (status, _value) = post(registration_app(&test_db), "/register", &body, None).await;
    assert_eq!(status, StatusCode::OK, "the account exists");
    let router = app(&ServerConfig::default(), Some(test_db.db().clone()));
    for attempt in 1..=10 {
        let name = if attempt <= 5 { "Alice" } else { "alice" };
        let (status, _value) = post(router.clone(), "/login", &wrong_login(name), None).await;
        assert_eq!(
            status,
            StatusCode::UNAUTHORIZED,
            "failure {attempt} ({name}) is a 401"
        );
    }
    let (status, _headers, _value) =
        post_with_headers(router.clone(), "/login", &wrong_login("Alice"), None).await;
    assert_eq!(
        status,
        StatusCode::TOO_MANY_REQUESTS,
        "the case-insensitive name is blocked"
    );
    let (status, _value) = post(router, "/login", &wrong_login("bob"), None).await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "another account is not affected by alice's failures"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn register_and_other_routes_unchanged_without_peer_address() {
    let test_db = TestDb::new().await;
    let router = registration_app(&test_db);
    // The in-process router carries no peer address, so every register
    // attempt shares the one unresolved-address register bucket, and the
    // register address limit applies.
    let mut last_token: Option<String> = None;
    for number in 1..=25 {
        let name = format!("user{number:02}");
        let body = json!({"username": name, "password": "correct horse battery"}).to_string();
        let (status, value) = post(router.clone(), "/register", &body, None).await;
        let expected = if number <= 20 {
            // REGISTER_ADDR_LIMIT (crates/api/src/login_limit.rs)
            StatusCode::OK
        } else {
            StatusCode::TOO_MANY_REQUESTS
        };
        assert_eq!(
            status, expected,
            "registering {name}: the shared unknown bucket limits it"
        );
        let value = match expected {
            StatusCode::OK => value,
            _ => continue,
        };
        last_token = Some(
            value["token"]
                .as_str()
                .expect("a token is returned")
                .to_string(),
        );
    }
    let token = last_token.expect("a token was returned");
    let (status, value) = post(router, "/logout", "", Some(token.as_str())).await;
    assert_eq!(status, StatusCode::OK, "logout still works");
    assert_eq!(value["message"], "ok", "the Piped response is returned");
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn register_trims_and_refuses_lookalike_names() {
    let test_db = TestDb::new().await;
    let router = registration_app(&test_db);
    let body = json!({"username": "  Carol.B ", "password": "correct horse battery"}).to_string();
    let (status, _value) = post(router.clone(), "/register", &body, None).await;
    assert_eq!(status, StatusCode::OK, "a padded plain name registers");
    let stored = test_db
        .db()
        .user_by_username("carol.b")
        .await
        .expect("the lookup succeeds");
    assert!(
        stored.is_some(),
        "the name is stored trimmed and lowercased"
    );
    for name in ["c\u{0430}rol", "car\u{200b}ol", "zoë", "carol b"] {
        let body = json!({"username": name, "password": "correct horse battery"}).to_string();
        let (status, value) = post(router.clone(), "/register", &body, None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{name:?} is refused");
        assert_eq!(
            value["message"],
            auth::USERNAME_CHARACTERS,
            "{name:?}: the refusal names the allowed characters"
        );
    }
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn an_account_from_before_the_name_rule_still_signs_in() {
    let test_db = TestDb::new().await;
    let hash = auth::hash_password("correct horse battery").expect("the password hashes");
    test_db
        .db()
        .create_user("zoë", &hash, false)
        .await
        .expect("an old-style account is stored directly");
    let (status, value) = post(
        app(&ServerConfig::default(), Some(test_db.db().clone())),
        "/login",
        &json!({"username": "zoë", "password": "correct horse battery"}).to_string(),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the old name signs in");
    assert!(value["token"].is_string(), "a token is returned");
    test_db.drop_schema().await;
}
