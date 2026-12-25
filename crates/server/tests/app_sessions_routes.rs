//! `/x/app/v1/sessions` (api-app-2): a device signs in under a name, the
//! user sees and revokes where they are signed in, and nobody reaches
//! another user's sessions.

mod common;

use axum::Router;
use axum::http::StatusCode;
use db::TestDb;
use serde_json::{Value, json};
use server::server_config::ServerConfig;

use common::accounts::{app, delete_text, get_json, post, register};

const PATH: &str = "/x/app/v1/sessions";
const PASSWORD: &str = "correct horse battery";

fn router(test_db: &TestDb, login_required: bool) -> Router {
    let mut config = ServerConfig::default();
    config.accounts.registration_enabled = true;
    config.accounts.login_required = login_required;
    app(&config, Some(test_db.db().clone()))
}

fn sign_in_body(name: &str, password: &str, device: &str) -> String {
    json!({ "username": name, "password": password, "deviceName": device }).to_string()
}

/// Signs `name` in on `device`: the bearer value and the session.
async fn sign_in(router: &Router, name: &str, device: &str) -> (String, Value) {
    let body = sign_in_body(name, PASSWORD, device);
    let (status, answer) = post(router.clone(), PATH, &body, None).await;
    assert_eq!(status, StatusCode::CREATED, "{answer}");
    let token = answer["token"].as_str().expect("a token");
    (format!("Bearer {token}"), answer["session"].clone())
}

#[tokio::test]
#[ignore = "requires test database"]
async fn a_device_signs_in_and_is_listed_and_revoked() {
    let test_db = TestDb::new().await;
    // With the login gate on: signing in must still be possible.
    let router = router(&test_db, true);
    let web = format!("Bearer {}", register(router.clone(), "alice").await);
    let (phone, session) = sign_in(&router, "alice", " Pixel 9 ").await;
    assert_eq!(session["deviceName"], "Pixel 9", "trimmed");
    assert_eq!(session["current"], true);

    let (status, me) = get_json(router.clone(), "/x/app/v1/me", Some(&phone)).await;
    assert_eq!(status, StatusCode::OK, "the token works: {me}");

    let (_, listed) = get_json(router.clone(), PATH, Some(&web)).await;
    let sessions = listed["sessions"].as_array().expect("a list");
    assert_eq!(sessions.len(), 2, "{listed}");
    for entry in sessions {
        let is_phone = entry["deviceName"] == "Pixel 9";
        assert_eq!(entry["current"], !is_phone, "the asking session: {entry}");
        assert!(entry.get("token").is_none(), "never a token: {entry}");
    }

    let path = format!("{PATH}/{}", session["id"].as_str().expect("an id"));
    let (status, ..) = delete_text(router.clone(), &path, "", Some(&web)).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, body) = get_json(router, "/x/app/v1/me", Some(&phone)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "the phone is signed out");
    assert_eq!(body["code"], "login_required");
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn bad_sign_ins_say_why() {
    let test_db = TestDb::new().await;
    let router = router(&test_db, false);
    register(router.clone(), "alice").await;
    let cases = [
        (
            sign_in_body("alice", "wrong password", "Pixel"),
            StatusCode::UNAUTHORIZED,
            "bad_credentials",
        ),
        (
            sign_in_body("nobody", PASSWORD, "Pixel"),
            StatusCode::UNAUTHORIZED,
            "bad_credentials",
        ),
        (
            sign_in_body("alice", PASSWORD, "  "),
            StatusCode::BAD_REQUEST,
            "invalid_request",
        ),
        (
            json!({ "username": "alice", "password": PASSWORD }).to_string(),
            StatusCode::BAD_REQUEST,
            "invalid_request",
        ),
    ];
    for (body, status, code) in cases {
        let (answered, answer) = post(router.clone(), PATH, &body, None).await;
        assert_eq!(answered, status, "{answer}");
        assert_eq!(answer["code"], code, "{answer}");
    }
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn repeated_wrong_passwords_are_limited() {
    let test_db = TestDb::new().await;
    let router = router(&test_db, false);
    register(router.clone(), "alice").await;
    let wrong = sign_in_body("alice", "wrong password", "Pixel");
    let mut last = Value::Null;
    for _ in 0..40 {
        let (status, answer) = post(router.clone(), PATH, &wrong, None).await;
        last = answer;
        if status == StatusCode::TOO_MANY_REQUESTS {
            break;
        }
    }
    assert_eq!(last["code"], "too_many_requests", "the /login limiter");
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn another_users_session_cannot_be_revoked() {
    let test_db = TestDb::new().await;
    let router = router(&test_db, false);
    register(router.clone(), "alice").await;
    let bob = format!("Bearer {}", register(router.clone(), "bob").await);
    let (phone, session) = sign_in(&router, "alice", "Pixel").await;

    let path = format!("{PATH}/{}", session["id"].as_str().expect("an id"));
    for target in [path.as_str(), "/x/app/v1/sessions/not-an-id"] {
        let (status, ..) = delete_text(router.clone(), target, "", Some(&bob)).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{target}");
    }
    let (status, _) = get_json(router, "/x/app/v1/me", Some(&phone)).await;
    assert_eq!(status, StatusCode::OK, "alice's phone stays signed in");
    test_db.drop_schema().await;
}
