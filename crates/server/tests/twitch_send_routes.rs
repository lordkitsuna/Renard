//! Route tests for the Twitch chat-send `/x/` endpoints: session-only
//! auth, the device-code link lifecycle (start, paced polls, expiry,
//! ownership), the account view and unlink, chat-send validation and
//! outcome mapping, the per-user send limiter, and the `chatSend`
//! extension in `/config`. The Twitch/database side is a fake
//! [`api::TwitchChatSend`] — no network; the account rows are the test
//! database.

mod common;

use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;

use api::ChatSendFuture;
use api::DeviceStart;
use api::LinkStartError;
use api::LinkStatus;
use api::SendOutcome;
use api::TwitchAccountView;
use api::TwitchChatSend;
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Method, Request, StatusCode, header};
use db::TestDb;
use serde_json::Value;
use server::app::build_api_state;
use server::server_config::ServerConfig;
use tower::ServiceExt;

use common::accounts::{INVALID_SESSION, NOT_ENABLED, register};

/// The device code the fake start hands out: the routes must never let it
/// appear in a response.
const FAKE_DEVICE_CODE: &str = "fake-device-code-never-leaks";

/// What the fake sender did, shared so the test can read it after the
/// sender moved into the router.
#[derive(Clone, Default)]
struct SenderLog {
    sent: Arc<Mutex<Vec<(String, String)>>>,
    polled_codes: Arc<Mutex<Vec<String>>>,
}

/// The fake sender: scripted answers plus a record of what the routes
/// asked for.
struct FakeSender {
    start_fails: bool,
    /// The interval the start asks the page to poll at.
    interval: Duration,
    /// The poll answers, in order (the last one repeats).
    polls: Mutex<Vec<LinkStatus>>,
    account: Option<TwitchAccountView>,
    unlink_result: bool,
    send_outcome: SendOutcome,
    log: SenderLog,
}

impl FakeSender {
    fn new() -> Self {
        Self {
            start_fails: false,
            interval: Duration::from_secs(0),
            polls: Mutex::new(Vec::new()),
            account: None,
            unlink_result: false,
            send_outcome: SendOutcome::Sent,
            log: SenderLog::default(),
        }
    }

    /// A sender whose polls wait `secs` between upstream calls.
    fn paced(polls: Vec<LinkStatus>) -> Self {
        Self {
            interval: Duration::from_secs(5),
            ..Self::new()
        }
        .with_polls(polls)
    }

    fn with_polls(mut self, polls: Vec<LinkStatus>) -> Self {
        *self.polls.get_mut().expect("no poisoned locks") = polls;
        self
    }

    fn with_account(mut self, login: &str) -> Self {
        self.account = Some(TwitchAccountView {
            login: login.to_string(),
            display_name: login.to_string(),
            scopes: "user:write:chat".to_string(),
            expires_at: time::OffsetDateTime::now_utc() + time::Duration::hours(6),
        });
        self
    }
}

impl TwitchChatSend for FakeSender {
    fn start_device(&self) -> ChatSendFuture<Result<DeviceStart, LinkStartError>> {
        let fails = self.start_fails;
        let interval = self.interval;
        Box::pin(async move {
            if fails {
                return Err(LinkStartError::Upstream);
            }
            Ok(DeviceStart {
                user_code: "ABCD-EFGH".to_string(),
                verification_uri: "https://www.twitch.tv/activate".to_string(),
                expires_in: Duration::from_secs(1800),
                interval,
                device_code: FAKE_DEVICE_CODE.to_string(),
            })
        })
    }

    fn poll_link(&self, _user_id: uuid::Uuid, device_code: &str) -> ChatSendFuture<LinkStatus> {
        self.log
            .polled_codes
            .lock()
            .expect("no poisoned locks")
            .push(device_code.to_string());
        let next = {
            let mut polls = self.polls.lock().expect("no poisoned locks");
            if polls.len() > 1 {
                polls.remove(0)
            } else {
                polls.first().cloned().unwrap_or(LinkStatus::Pending)
            }
        };
        Box::pin(async move { next })
    }

    fn account(&self, _user_id: uuid::Uuid) -> ChatSendFuture<Option<TwitchAccountView>> {
        let account = self.account.clone();
        Box::pin(async move { account })
    }

    fn unlink(&self, _user_id: uuid::Uuid) -> ChatSendFuture<bool> {
        let result = self.unlink_result;
        Box::pin(async move { result })
    }

    fn send<'a>(
        &'a self,
        _user_id: uuid::Uuid,
        login: &'a str,
        text: &'a str,
    ) -> ChatSendFuture<SendOutcome> {
        self.log
            .sent
            .lock()
            .expect("no poisoned locks")
            .push((login.to_string(), text.to_string()));
        let outcome = self.send_outcome.clone();
        Box::pin(async move { outcome })
    }
}

/// A router with the account database and the fake sender.
fn twitch_app(test_db: &TestDb, sender: FakeSender) -> Router {
    let mut config = ServerConfig::default();
    config.accounts.registration_enabled = true;
    let state = build_api_state(
        &config,
        common::StubExtractor,
        relay::RelayConfig::default(),
        Some(test_db.db().clone()),
    )
    .with_twitch_send(Some(Arc::new(sender)));
    api::router(state)
}

/// The same router without a sender: linking and sending are disabled.
fn disabled_app(test_db: &TestDb) -> Router {
    let mut config = ServerConfig::default();
    config.accounts.registration_enabled = true;
    let state = build_api_state(
        &config,
        common::StubExtractor,
        relay::RelayConfig::default(),
        Some(test_db.db().clone()),
    )
    .with_twitch_send(None);
    api::router(state)
}

/// A router without a database at all.
fn no_db_app() -> Router {
    let state = build_api_state(
        &ServerConfig::default(),
        common::StubExtractor,
        relay::RelayConfig::default(),
        None,
    )
    .with_twitch_send(Some(Arc::new(FakeSender::new())));
    api::router(state)
}

/// One request; `auth` goes in as a bearer token.
async fn request(
    router: Router,
    method: Method,
    uri: &str,
    auth: Option<&str>,
    body: Option<&str>,
) -> (StatusCode, Value, HeaderMap) {
    let mut builder = Request::builder().method(method.clone()).uri(uri);
    if let Some(token) = auth {
        builder = builder.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    if body.is_some() {
        builder = builder.header(header::CONTENT_TYPE, "application/json");
    }
    let request = builder
        .body(Body::from(body.unwrap_or_default().to_string()))
        .expect("the request builds");
    let response = router
        .oneshot(request)
        .await
        .expect("the request is served");
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = to_bytes(response.into_body(), 1 << 20)
        .await
        .expect("the body reads");
    let value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, value, headers)
}

async fn send_json(
    router: Router,
    method: Method,
    uri: &str,
    auth: &str,
    body: &str,
) -> (StatusCode, Value, HeaderMap) {
    request(router, method, uri, Some(auth), Some(body)).await
}

/// Starts a link and returns its id.
async fn start_link(router: Router, token: &str) -> String {
    let (status, value, _) =
        send_json(router, Method::POST, "/x/twitch/link/start", token, "{}").await;
    assert_eq!(status, StatusCode::OK, "the link starts: {value}");
    value["linkId"].as_str().expect("a linkId").to_string()
}

#[tokio::test]
async fn no_database_reports_accounts_disabled() {
    let (status, value, _) = request(
        no_db_app(),
        Method::GET,
        "/x/twitch/account",
        Some("anything"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "no database is a 404");
    assert_eq!(value["error"], NOT_ENABLED, "the accounts answer");
}

#[tokio::test]
#[ignore = "requires test database"]
async fn routes_require_a_login_session() {
    let test_db = TestDb::new().await;
    let router = twitch_app(&test_db, FakeSender::new());
    let (status, value, _) = request(
        router.clone(),
        Method::POST,
        "/x/twitch/link/start",
        None,
        Some("{}"),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "no session is a 401");
    assert_eq!(value["error"], INVALID_SESSION, "the session-ID answer");
}

#[tokio::test]
#[ignore = "requires test database"]
async fn api_keys_cannot_send_or_link() {
    let test_db = TestDb::new().await;
    let router = twitch_app(&test_db, FakeSender::new());
    let token = register(router.clone(), "alice").await;
    let (status, value) = common::accounts::post(
        router.clone(),
        "/x/api-keys",
        r#"{"name":"twitch-test"}"#,
        Some(&format!("Bearer {token}")),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "a key is minted: {value}");
    let key = value["key"].as_str().expect("the full key").to_string();
    let request = Request::builder()
        .method(Method::POST)
        .uri("/x/chat/twitch/someone/send")
        .header(header::AUTHORIZATION, format!("Key {key}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"text":"hello"}"#))
        .expect("the request builds");
    let response = router.oneshot(request).await.expect("served");
    assert_eq!(
        response.status(),
        StatusCode::UNAUTHORIZED,
        "a key is not a session"
    );
}

#[tokio::test]
#[ignore = "requires test database"]
async fn without_a_sender_the_routes_answer_503() {
    let test_db = TestDb::new().await;
    let router = disabled_app(&test_db);
    let token = register(router.clone(), "carol").await;
    for (method, uri) in [
        (Method::POST, "/x/twitch/link/start"),
        (Method::GET, "/x/twitch/link/whatever"),
        (Method::GET, "/x/twitch/account"),
        (Method::DELETE, "/x/twitch/account"),
    ] {
        let (status, value, _) = request(router.clone(), method, uri, Some(&token), None).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{uri}");
        assert!(
            value["error"]
                .as_str()
                .is_some_and(|text| text.contains("not configured")),
            "the disabled answer says so: {value}"
        );
    }
    let (status, _, _) = send_json(
        router,
        Method::POST,
        "/x/chat/twitch/someone/send",
        &token,
        r#"{"text":"hello"}"#,
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "sending too");
}

#[tokio::test]
#[ignore = "requires test database"]
async fn link_start_returns_the_browser_fields_and_never_the_device_code() {
    let test_db = TestDb::new().await;
    let router = twitch_app(&test_db, FakeSender::new());
    let token = register(router.clone(), "dave").await;
    let (status, value, _) =
        send_json(router, Method::POST, "/x/twitch/link/start", &token, "{}").await;
    assert_eq!(status, StatusCode::OK, "the start answers");
    assert_eq!(value["userCode"], "ABCD-EFGH", "the code to type");
    assert_eq!(
        value["verificationUri"], "https://www.twitch.tv/activate",
        "where to type it"
    );
    // Twitch says 1800 s; the store caps the pending link at 900.
    assert_eq!(value["expiresIn"], 900, "the TTL is capped");
    assert_eq!(value["interval"], 0, "the interval is echoed");
    assert!(
        !value.to_string().contains(FAKE_DEVICE_CODE),
        "the device code stays server-side"
    );
}

#[tokio::test]
#[ignore = "requires test database"]
async fn a_second_start_replaces_the_first_link() {
    let test_db = TestDb::new().await;
    let router = twitch_app(&test_db, FakeSender::new());
    let token = register(router.clone(), "erin").await;
    let first = start_link(router.clone(), &token).await;
    let second = start_link(router.clone(), &token).await;
    assert_ne!(first, second, "a new link id each start");
    let (status, _, _) = request(
        router,
        Method::GET,
        &format!("/x/twitch/link/{first}"),
        Some(&token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "the old link is gone");
}

#[tokio::test]
#[ignore = "requires test database"]
async fn polls_report_pending_then_linked_and_drop_the_link() {
    let test_db = TestDb::new().await;
    let sender = FakeSender::new().with_polls(vec![
        LinkStatus::Pending,
        LinkStatus::Linked {
            login: "coolstreamer".to_string(),
        },
    ]);
    let log = sender.log.clone();
    let router = twitch_app(&test_db, sender);
    let token = register(router.clone(), "gina").await;
    let link = start_link(router.clone(), &token).await;
    let (status, value, _) = request(
        router.clone(),
        Method::GET,
        &format!("/x/twitch/link/{link}"),
        Some(&token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the first poll answers");
    assert_eq!(value["status"], "pending", "still waiting");
    let (status, value, _) = request(
        router.clone(),
        Method::GET,
        &format!("/x/twitch/link/{link}"),
        Some(&token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the second poll answers");
    assert_eq!(value["status"], "linked", "the poll notices the grant");
    assert_eq!(value["login"], "coolstreamer", "and names the login");
    let (status, _, _) = request(
        router,
        Method::GET,
        &format!("/x/twitch/link/{link}"),
        Some(&token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "a finished link is dropped");
    let codes = log.polled_codes.lock().expect("no poisoned locks");
    assert!(
        codes.iter().all(|code| code == FAKE_DEVICE_CODE),
        "the route hands the stored device code to the sender"
    );
}

#[tokio::test]
#[ignore = "requires test database"]
async fn polls_are_paced_and_stay_pending() {
    let test_db = TestDb::new().await;
    // A five-second interval: the second poll right away is too early.
    let sender = FakeSender::paced(vec![LinkStatus::Pending; 3]);
    let router = twitch_app(&test_db, sender);
    let token = register(router.clone(), "heidi").await;
    let link = start_link(router.clone(), &token).await;
    let (status, _, headers) = request(
        router.clone(),
        Method::GET,
        &format!("/x/twitch/link/{link}"),
        Some(&token),
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::TOO_MANY_REQUESTS,
        "too early is paced back"
    );
    assert!(
        headers.contains_key(header::RETRY_AFTER),
        "the pace comes with a Retry-After"
    );
    let (status, _, _) = request(
        router.clone(),
        Method::GET,
        &format!("/x/twitch/link/{link}"),
        Some(&token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "still too early");
    tokio::time::sleep(Duration::from_secs(5)).await;
    let (status, value, _) = request(
        router,
        Method::GET,
        &format!("/x/twitch/link/{link}"),
        Some(&token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the interval has passed");
    assert_eq!(value["status"], "pending", "the link is still pending");
}

#[tokio::test]
#[ignore = "requires test database"]
async fn expired_links_report_once_then_are_gone() {
    let test_db = TestDb::new().await;
    let sender = FakeSender::new().with_polls(vec![LinkStatus::Expired]);
    let router = twitch_app(&test_db, sender);
    let token = register(router.clone(), "ivan").await;
    let link = start_link(router.clone(), &token).await;
    let (status, value, _) = request(
        router.clone(),
        Method::GET,
        &format!("/x/twitch/link/{link}"),
        Some(&token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "expired is reported");
    assert_eq!(value["status"], "expired", "as expired");
    let (status, _, _) = request(
        router,
        Method::GET,
        &format!("/x/twitch/link/{link}"),
        Some(&token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "and the link is dropped");
}

#[tokio::test]
#[ignore = "requires test database"]
async fn another_users_link_is_not_found() {
    let test_db = TestDb::new().await;
    let router = twitch_app(&test_db, FakeSender::new());
    let alice = register(router.clone(), "judy").await;
    let bob = register(router.clone(), "mallory").await;
    let link = start_link(router.clone(), &alice).await;
    let (status, _, _) = request(
        router,
        Method::GET,
        &format!("/x/twitch/link/{link}"),
        Some(&bob),
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "a foreign link is nobody else's business"
    );
}

#[tokio::test]
#[ignore = "requires test database"]
async fn account_reports_the_link_or_404() {
    let test_db = TestDb::new().await;
    let router = twitch_app(&test_db, FakeSender::new().with_account("coolstreamer"));
    let token = register(router.clone(), "nina").await;
    let (status, value, _) =
        request(router, Method::GET, "/x/twitch/account", Some(&token), None).await;
    assert_eq!(status, StatusCode::OK, "the link is reported");
    assert_eq!(value["login"], "coolstreamer", "camelCase view");
    assert_eq!(value["scopes"], "user:write:chat", "the granted scopes");

    let router = twitch_app(&test_db, FakeSender::new());
    let token = register(router.clone(), "oscar").await;
    let (status, _, _) =
        request(router, Method::GET, "/x/twitch/account", Some(&token), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "unlinked is a 404");
}

#[tokio::test]
#[ignore = "requires test database"]
async fn unlink_reports_204_or_404() {
    let test_db = TestDb::new().await;
    let mut sender = FakeSender::new().with_account("coolstreamer");
    sender.unlink_result = true;
    let router = twitch_app(&test_db, sender);
    let token = register(router.clone(), "peggy").await;
    let (status, _, _) = request(
        router,
        Method::DELETE,
        "/x/twitch/account",
        Some(&token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "the link is gone");

    let router = twitch_app(&test_db, FakeSender::new());
    let token = register(router.clone(), "richard").await;
    let (status, _, _) = request(
        router,
        Method::DELETE,
        "/x/twitch/account",
        Some(&token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "nothing to unlink");
}

#[tokio::test]
#[ignore = "requires test database"]
async fn send_forwards_the_trimmed_text_and_answers_204() {
    let test_db = TestDb::new().await;
    let sender = FakeSender::new();
    let log = sender.log.clone();
    let router = twitch_app(&test_db, sender);
    let token = register(router.clone(), "sue").await;
    let (status, _, _) = send_json(
        router,
        Method::POST,
        "/x/chat/twitch/coolstreamer/send",
        &token,
        r#"{"text":"  hello world  "}"#,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "the send is accepted");
    let sent = log.sent.lock().expect("no poisoned locks").clone();
    assert_eq!(
        sent,
        vec![("coolstreamer".to_string(), "hello world".to_string())],
        "the route trims the text and names the channel"
    );
}

/// Outcome mapping: one fake outcome, one status code.
async fn outcome_status(outcome: SendOutcome) -> StatusCode {
    let test_db = TestDb::new().await;
    let mut sender = FakeSender::new();
    sender.send_outcome = outcome;
    let router = twitch_app(&test_db, sender);
    let token = register(router.clone(), "trent").await;
    let (status, _, _) = send_json(
        router,
        Method::POST,
        "/x/chat/twitch/coolstreamer/send",
        &token,
        r#"{"text":"hello"}"#,
    )
    .await;
    status
}

#[tokio::test]
#[ignore = "requires test database"]
async fn send_outcomes_map_to_documented_statuses() {
    assert_eq!(
        outcome_status(SendOutcome::RelinkRequired).await,
        StatusCode::CONFLICT,
        "a dead link asks for a relink"
    );
    assert_eq!(
        outcome_status(SendOutcome::TwitchRefused).await,
        StatusCode::FORBIDDEN,
        "Twitch's refusal passes through"
    );
    assert_eq!(
        outcome_status(SendOutcome::UnknownChannel).await,
        StatusCode::NOT_FOUND,
        "an unknown channel is a 404"
    );
    assert_eq!(
        outcome_status(SendOutcome::Upstream).await,
        StatusCode::BAD_GATEWAY,
        "an upstream failure is a 502"
    );
    assert_eq!(
        outcome_status(SendOutcome::Dropped {
            categories: vec!["simero".to_string()]
        })
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "a held message is a 422"
    );
    assert_eq!(
        outcome_status(SendOutcome::RateLimited).await,
        StatusCode::TOO_MANY_REQUESTS,
        "Twitch's own cap passes through"
    );
}

#[tokio::test]
#[ignore = "requires test database"]
async fn send_held_by_automod_reports_the_drop_reason() {
    let test_db = TestDb::new().await;
    let mut sender = FakeSender::new();
    sender.send_outcome = SendOutcome::Dropped {
        categories: vec!["profanity".to_string(), "simero".to_string()],
    };
    let router = twitch_app(&test_db, sender);
    let token = register(router.clone(), "vera").await;
    let (status, value, _) = send_json(
        router,
        Method::POST,
        "/x/chat/twitch/coolstreamer/send",
        &token,
        r#"{"text":"hello"}"#,
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "held is a 422");
    assert_eq!(value["error"], "unprocessable", "the error kind");
    assert_eq!(
        value["dropReason"],
        serde_json::json!(["profanity", "simero"]),
        "Twitch's categories are forwarded"
    );
}

#[tokio::test]
#[ignore = "requires test database"]
async fn send_rejects_bad_input_before_twitch() {
    let test_db = TestDb::new().await;
    let router = twitch_app(&test_db, FakeSender::new());
    let token = register(router.clone(), "um").await;
    // Blank, over-long and control-character texts, and the long one just
    // at the limit passes.
    let over_long = format!(r#"{{"text":"{}"}}"#, "x".repeat(501));
    let at_limit = format!(r#"{{"text":"{}"}}"#, "x".repeat(500));
    let bad_bodies = [
        r#"{"text":"   "}"#,
        &over_long,
        r#"{"text":"bad\u0007bell"}"#,
    ];
    for body in bad_bodies {
        let (status, _, _) = send_json(
            router.clone(),
            Method::POST,
            "/x/chat/twitch/coolstreamer/send",
            &token,
            body,
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "bad text {body:?}");
    }
    let (status, _, _) = send_json(
        router.clone(),
        Method::POST,
        "/x/chat/twitch/coolstreamer/send",
        &token,
        &at_limit,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NO_CONTENT,
        "exactly 500 characters pass"
    );
    // Unknown fields are rejected (deny_unknown_fields).
    let (status, _, _) = send_json(
        router.clone(),
        Method::POST,
        "/x/chat/twitch/coolstreamer/send",
        &token,
        r#"{"text":"hi","extra":true}"#,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "unknown fields are a 400");
    // A channel login Twitch would not accept.
    let (status, _, _) = send_json(
        router.clone(),
        Method::POST,
        "/x/chat/twitch/Bad%20Login/send",
        &token,
        r#"{"text":"hi"}"#,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "a bad login is a 400");
    // And so is the wrong content type.
    let request = Request::builder()
        .method(Method::POST)
        .uri("/x/chat/twitch/coolstreamer/send")
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(header::CONTENT_TYPE, "text/plain")
        .body(Body::from("hello"))
        .expect("the request builds");
    let response = router.oneshot(request).await.expect("served");
    assert_eq!(
        response.status(),
        StatusCode::BAD_REQUEST,
        "a non-JSON content type is a 400"
    );
}

#[tokio::test]
#[ignore = "requires test database"]
async fn the_send_limiter_caps_bursts_and_says_retry_after() {
    let test_db = TestDb::new().await;
    let router = twitch_app(&test_db, FakeSender::new());
    let token = register(router.clone(), "victor").await;
    for _ in 0..api::SEND_LIMIT {
        let (status, _, _) = send_json(
            router.clone(),
            Method::POST,
            "/x/chat/twitch/coolstreamer/send",
            &token,
            r#"{"text":"hello"}"#,
        )
        .await;
        assert_eq!(status, StatusCode::NO_CONTENT, "under the cap");
    }
    let (status, _, headers) = send_json(
        router,
        Method::POST,
        "/x/chat/twitch/coolstreamer/send",
        &token,
        r#"{"text":"one too many"}"#,
    )
    .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "the cap bites");
    assert!(
        headers
            .get(header::RETRY_AFTER)
            .is_some_and(|value| value.to_str().is_ok_and(|text| !text.is_empty())),
        "the limiter names a wait"
    );
}

#[tokio::test]
#[ignore = "requires test database"]
async fn config_advertises_chat_send_only_with_a_sender() {
    let test_db = TestDb::new().await;
    let extensions_of = |router: Router| async move {
        let response = router
            .oneshot(
                Request::builder()
                    .uri("/config")
                    .body(Body::empty())
                    .expect("the request builds"),
            )
            .await
            .expect("served");
        let bytes = to_bytes(response.into_body(), 1 << 20)
            .await
            .expect("the body reads");
        let value: Value = serde_json::from_slice(&bytes).expect("the config is JSON");
        value["extensions"]
            .as_array()
            .expect("the extension list")
            .iter()
            .map(|name| name.as_str().expect("string names").to_string())
            .collect::<Vec<String>>()
    };
    let with = extensions_of(twitch_app(&test_db, FakeSender::new())).await;
    assert!(
        with.contains(&"chatSend".to_string()),
        "a configured sender is advertised"
    );
    let without = extensions_of(disabled_app(&test_db)).await;
    assert!(
        !without.contains(&"chatSend".to_string()),
        "no sender means no chatSend name"
    );
}
