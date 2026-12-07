//! Route tests for Twitch chat sending in the web UI (twitch-send-2): the
//! "Twitch chat" settings section (link with the device code, check,
//! unlink) and the send box of `/ui/tw/{login}` (htmx and plain posts,
//! outcomes, CSRF). The Twitch side is a fake [`api::TwitchChatSend`] — no
//! network for linking or sending; accounts live in the test database.

mod common;

use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;

use api::{
    ChatSendFuture, DeviceStart, LinkStartError, LinkStatus, SendOutcome, TwitchAccountView,
    TwitchChatSend,
};
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Request, StatusCode, header};
use db::TestDb;
use server::app::build_api_state;
use server::server_config::ServerConfig;
use tower::ServiceExt;

use common::accounts::register;

const ORIGIN: &str = "http://localhost";
/// The device code the fake start hands out: never shown on a page.
const FAKE_DEVICE_CODE: &str = "fake-device-code-never-leaks";

/// The fake sender: scripted answers plus a record of the sends.
struct FakeSender {
    polls: Mutex<Vec<LinkStatus>>,
    account: Option<TwitchAccountView>,
    send_outcome: SendOutcome,
    sent: Arc<Mutex<Vec<(String, String)>>>,
}

impl FakeSender {
    fn new() -> Self {
        Self {
            polls: Mutex::new(Vec::new()),
            account: None,
            send_outcome: SendOutcome::Sent,
            sent: Arc::default(),
        }
    }

    fn with_polls(self, polls: Vec<LinkStatus>) -> Self {
        *self.polls.lock().expect("no poisoned locks") = polls;
        self
    }

    fn linked(mut self, login: &str) -> Self {
        self.account = Some(TwitchAccountView {
            login: login.to_owned(),
            display_name: format!("{login}_Display"),
            scopes: "user:write:chat".to_owned(),
            expires_at: time::OffsetDateTime::now_utc() + time::Duration::hours(6),
        });
        self
    }

    fn sending(mut self, outcome: SendOutcome) -> Self {
        self.send_outcome = outcome;
        self
    }
}

impl TwitchChatSend for FakeSender {
    fn start_device(&self) -> ChatSendFuture<Result<DeviceStart, LinkStartError>> {
        Box::pin(async move {
            Ok(DeviceStart {
                user_code: "ABCD-EFGH".to_owned(),
                verification_uri: "https://www.twitch.tv/activate".to_owned(),
                expires_in: Duration::from_secs(1800),
                interval: Duration::from_secs(0),
                device_code: FAKE_DEVICE_CODE.to_owned(),
            })
        })
    }

    fn poll_link(&self, _user_id: uuid::Uuid, _device_code: &str) -> ChatSendFuture<LinkStatus> {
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
        let linked = self.account.is_some();
        Box::pin(async move { linked })
    }

    fn send<'a>(
        &'a self,
        _user_id: uuid::Uuid,
        login: &'a str,
        text: &'a str,
    ) -> ChatSendFuture<SendOutcome> {
        self.sent
            .lock()
            .expect("no poisoned locks")
            .push((login.to_owned(), text.to_owned()));
        let outcome = self.send_outcome.clone();
        Box::pin(async move { outcome })
    }
}

/// The full app (API + web UI) with the test database and `sender`.
fn app(test_db: &TestDb, sender: Option<FakeSender>) -> Router {
    let mut config = ServerConfig::default();
    config.accounts.registration_enabled = true;
    let state = build_api_state(
        &config,
        common::StubExtractor,
        relay::RelayConfig::default(),
        Some(test_db.db().clone()),
    )
    .with_twitch_send(sender.map(|sender| Arc::new(sender) as Arc<dyn TwitchChatSend>));
    api::router(state.clone()).merge(web::router(state))
}

async fn send(
    router: &Router,
    method: &str,
    path: &str,
    (cookie, htmx): (Option<&str>, bool),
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
    if htmx {
        builder = builder.header("HX-Request", "true");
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

/// The CSRF token the web UI computes for a session token.
fn csrf_of(token: &str) -> String {
    let digest = auth::hash_token(&format!("rustpiped-csrf-v1:{token}"));
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Registers `name`, signs in through the web form: cookie and CSRF token.
async fn signed_in(router: &Router, name: &str) -> (String, String) {
    register(router.clone(), name).await;
    let login = format!("username={name}&password=correct+horse+battery");
    let (status, headers, _) = send(router, "POST", "/ui/login", (None, false), &login).await;
    assert_eq!(status, StatusCode::SEE_OTHER, "the login redirects");
    let cookie = headers[header::SET_COOKIE].to_str().expect("cookie text");
    let pair = cookie.split(';').next().expect("name and value");
    let (_, token) = pair.split_once('=').expect("name=value");
    (
        format!("rp_session={}", token.trim()),
        csrf_of(token.trim()),
    )
}

/// The value of the hidden field `name` on `page`.
fn hidden(page: &str, name: &str) -> String {
    let marker = format!(r#"name="{name}" value=""#);
    let start = page
        .find(&marker)
        .unwrap_or_else(|| panic!("{name} on {page}"))
        + marker.len();
    page[start..].split('"').next().expect("value").to_owned()
}

#[tokio::test]
#[ignore = "requires test database"]
async fn settings_hide_the_section_without_a_sender() {
    let test_db = TestDb::new().await;
    let router = app(&test_db, None);
    let (cookie, _) = signed_in(&router, "alice").await;
    let (status, _, page) = send(&router, "GET", "/ui/settings", (Some(&cookie), false), "").await;
    assert_eq!(status, StatusCode::OK);
    assert!(!page.contains("Twitch chat"), "no section: {page}");
    let (_, _, page) = send(
        &router,
        "GET",
        "/ui/tw/somechan",
        (Some(&cookie), false),
        "",
    )
    .await;
    assert!(!page.contains("chat-send"), "no send box");
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn link_with_the_device_code_then_check() {
    let test_db = TestDb::new().await;
    let sender = FakeSender::new().with_polls(vec![
        LinkStatus::Pending,
        LinkStatus::Linked {
            login: "viewer_one".to_owned(),
        },
    ]);
    let router = app(&test_db, Some(sender));
    let (cookie, csrf) = signed_in(&router, "alice").await;

    let (_, _, page) = send(&router, "GET", "/ui/settings", (Some(&cookie), false), "").await;
    assert!(page.contains("Twitch chat"));
    assert!(page.contains(r#"action="/ui/settings/twitch/link""#));

    let (status, _, page) = send(
        &router,
        "POST",
        "/ui/settings/twitch/link",
        (Some(&cookie), false),
        &format!("csrf={csrf}"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(page.contains("ABCD-EFGH"), "the code is shown: {page}");
    assert!(page.contains(r#"href="https://www.twitch.tv/activate""#));
    assert!(
        !page.contains(FAKE_DEVICE_CODE),
        "the device code never leaks"
    );
    let link = hidden(&page, "link");

    let check = format!(
        "csrf={csrf}&link={link}&code=ABCD-EFGH&uri=https%3A%2F%2Fwww.twitch.tv%2Factivate"
    );
    let (_, _, page) = send(
        &router,
        "POST",
        "/ui/settings/twitch/check",
        (Some(&cookie), false),
        &check,
    )
    .await;
    assert!(page.contains("has not seen the code yet"), "{page}");
    assert!(page.contains("ABCD-EFGH"), "the code stays on the page");

    let (_, _, page) = send(
        &router,
        "POST",
        "/ui/settings/twitch/check",
        (Some(&cookie), false),
        &check,
    )
    .await;
    assert!(page.contains("Linked to Twitch as viewer_one."), "{page}");

    // The link is used up.
    let (_, _, page) = send(
        &router,
        "POST",
        "/ui/settings/twitch/check",
        (Some(&cookie), false),
        &check,
    )
    .await;
    assert!(page.contains("That sign-in expired"), "{page}");
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn another_users_link_cannot_be_checked() {
    let test_db = TestDb::new().await;
    let router = app(&test_db, Some(FakeSender::new()));
    let (alice, alice_csrf) = signed_in(&router, "alice").await;
    let (_, _, page) = send(
        &router,
        "POST",
        "/ui/settings/twitch/link",
        (Some(&alice), false),
        &format!("csrf={alice_csrf}"),
    )
    .await;
    let link = hidden(&page, "link");
    let (bob, bob_csrf) = signed_in(&router, "bob").await;
    let (_, _, page) = send(
        &router,
        "POST",
        "/ui/settings/twitch/check",
        (Some(&bob), false),
        &format!("csrf={bob_csrf}&link={link}&code=X&uri=x"),
    )
    .await;
    assert!(page.contains("That sign-in expired"), "{page}");
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn linked_accounts_can_unlink_and_get_a_send_box() {
    let test_db = TestDb::new().await;
    let router = app(&test_db, Some(FakeSender::new().linked("viewer_one")));
    let (cookie, csrf) = signed_in(&router, "alice").await;
    let (_, _, page) = send(&router, "GET", "/ui/settings", (Some(&cookie), false), "").await;
    assert!(page.contains("Linked as"), "{page}");
    assert!(page.contains("viewer_one_Display"));

    let (status, _, page) = send(
        &router,
        "GET",
        "/ui/tw/somechan",
        (Some(&cookie), false),
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(page.contains(r#"hx-post="/ui/tw/somechan/chat""#), "{page}");
    assert!(page.contains("Chat as viewer_one_Display"));

    // Signed out: no send box.
    let (_, _, page) = send(&router, "GET", "/ui/tw/somechan", (None, false), "").await;
    assert!(!page.contains("chat-send"));

    let (_, _, page) = send(
        &router,
        "POST",
        "/ui/settings/twitch/unlink",
        (Some(&cookie), false),
        &format!("csrf={csrf}"),
    )
    .await;
    assert!(page.contains("Twitch account unlinked."), "{page}");
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn unlinked_viewers_are_pointed_to_settings() {
    let test_db = TestDb::new().await;
    let router = app(&test_db, Some(FakeSender::new()));
    let (cookie, _) = signed_in(&router, "alice").await;
    let (_, _, page) = send(
        &router,
        "GET",
        "/ui/tw/somechan",
        (Some(&cookie), false),
        "",
    )
    .await;
    assert!(page.contains(r#"href="/ui/settings#twitch""#), "{page}");
    assert!(!page.contains(r#"hx-post="/ui/tw/somechan/chat""#));
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn sending_from_the_page() {
    let test_db = TestDb::new().await;
    let sender = FakeSender::new().linked("viewer_one");
    let sent = Arc::clone(&sender.sent);
    let router = app(&test_db, Some(sender));
    let (cookie, csrf) = signed_in(&router, "alice").await;

    // htmx: the send box comes back with the outcome and focus.
    let (status, _, body) = send(
        &router,
        "POST",
        "/ui/tw/somechan/chat",
        (Some(&cookie), true),
        &format!("csrf={csrf}&text=++hello+chat++"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("Sent."), "{body}");
    assert!(body.contains("autofocus"));
    assert!(!body.contains("<html"), "a fragment");
    assert_eq!(
        sent.lock().expect("no poisoned locks").as_slice(),
        [("somechan".to_owned(), "hello chat".to_owned())]
    );

    // Plain post: back to the channel.
    let (status, headers, _) = send(
        &router,
        "POST",
        "/ui/tw/somechan/chat",
        (Some(&cookie), false),
        &format!("csrf={csrf}&text=again"),
    )
    .await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(headers[header::LOCATION], "/ui/tw/somechan");

    // An empty message never reaches Twitch.
    let (_, _, body) = send(
        &router,
        "POST",
        "/ui/tw/somechan/chat",
        (Some(&cookie), true),
        &format!("csrf={csrf}&text=+++"),
    )
    .await;
    assert!(body.contains("Not sent:"), "{body}");
    assert_eq!(sent.lock().expect("no poisoned locks").len(), 2);

    // No CSRF token: refused before anything else.
    let (status, _, _) = send(
        &router,
        "POST",
        "/ui/tw/somechan/chat",
        (Some(&cookie), true),
        "text=sneaky",
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(sent.lock().expect("no poisoned locks").len(), 2);
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn send_outcomes_are_explained() {
    let test_db = TestDb::new().await;
    let sender = FakeSender::new()
        .linked("viewer_one")
        .sending(SendOutcome::RelinkRequired);
    let router = app(&test_db, Some(sender));
    let (cookie, csrf) = signed_in(&router, "alice").await;
    let (status, _, page) = send(
        &router,
        "POST",
        "/ui/tw/somechan/chat",
        (Some(&cookie), false),
        &format!("csrf={csrf}&text=hi"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(page.contains("Link your account again"), "{page}");
    assert!(page.contains(r#"href="/ui/tw/somechan""#));
    test_db.drop_schema().await;
}
