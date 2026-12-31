//! Route tests for the YouTube account section of `/ui/settings`
//! (yt-auth-3b): shown only with a sealing secret, the paste / test /
//! remove forms, their CSRF and origin checks, and that no cookie value
//! ever appears on a page. Cookie values are fakes; the stub extractor
//! answers a signed-in fetch by the fake `SAPISID` value.

mod common;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Request, StatusCode, header};
use db::TestDb;
use relay::RelayConfig;
use server::app::app_with_database;
use server::server_config::ServerConfig;
use tower::ServiceExt;

use common::accounts::{post, register};
use common::{
    AGE_WALLED_VIDEO, BOT_WALLED_TITLE, BOT_WALLED_VIDEO, GUEST_CUT_OFF_VIDEO, HANDOFF_VIDEO,
    SIGNED_IN_FETCHES_OF_HANDOFF, SIGNED_IN_FETCHES_OF_WALLED, StubExtractor,
};

const CORRECT_LOGIN: &str = "username=alice&password=correct+horse+battery";
const CROSS_SITE: &str = "Cross-site request rejected.";
const INVALID_CSRF: &str = "Invalid CSRF token.";

/// Sends a form-encoded request to the router with the given `Origin` and
/// `rp_session` cookie (when not `None`) and returns the status, the
/// response headers and the body text.
async fn send(
    router: &Router,
    method: &str,
    path: &str,
    origin: Option<&str>,
    cookie: Option<&str>,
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
    let bytes = to_bytes(response.into_body(), 64 * 1024)
        .await
        .expect("the body reads");
    (
        status,
        headers,
        String::from_utf8_lossy(&bytes).into_owned(),
    )
}

/// The token from the `rp_session` `Set-Cookie` on the response.
fn set_cookie_token(headers: &HeaderMap) -> String {
    let cookie = headers
        .get(header::SET_COOKIE)
        .expect("the cookie is set")
        .to_str()
        .expect("the cookie is text");
    let pair = cookie
        .split(';')
        .next()
        .expect("the name and value precede the attributes");
    let (_, token) = pair.split_once('=').expect("the cookie name and value");
    token.trim().to_string()
}

/// The CSRF token the web UI computes for a session token: the hex of
/// `sha256("rustpiped-csrf-v1:" + token)` (like the other web tests).
fn csrf_of(token: &str) -> String {
    let digest = auth::hash_token(&format!("rustpiped-csrf-v1:{token}"));
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        hex.push_str(&format!("{byte:02x}"));
    }
    hex
}

/// The web-UI login POST seen under `localhost`, returning the session
/// token from the cookie.
async fn ui_login(router: &Router) -> String {
    let (status, headers, _body) = send(
        router,
        "POST",
        "/ui/login",
        Some("http://localhost"),
        None,
        CORRECT_LOGIN,
    )
    .await;
    assert_eq!(status, StatusCode::SEE_OTHER, "the login redirects");
    set_cookie_token(&headers)
}

/// A registration-enabled router backed by the test database, with a
/// (fake) sealing secret when `with_secret`.
fn db_app(test_db: &TestDb, with_secret: bool) -> Router {
    let mut config = ServerConfig::default();
    config.accounts.registration_enabled = true;
    if with_secret {
        config.twitch.token_key = Some("test-token-key-that-is-at-least-32-chars".to_owned());
    }
    app_with_database(
        &config,
        StubExtractor,
        RelayConfig::default(),
        Some(test_db.db().clone()),
    )
}

/// Registers alice, signs her in through the web form and returns the
/// session cookie and CSRF token as one form-body suffix.
async fn signed_in(router: &Router) -> (String, String) {
    register(router.clone(), "alice").await;
    let token = ui_login(router).await;
    (format!("rp_session={token}"), csrf_of(&token))
}

/// Form-encodes one value (everything but ASCII alphanumerics escaped).
fn encode(value: &str) -> String {
    value
        .bytes()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() {
                (byte as char).to_string()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect()
}

const SECRET_VALUE: &str = "good-secret-value";

#[tokio::test]
#[ignore = "requires test database"]
async fn the_section_needs_a_secret() {
    let test_db = TestDb::new().await;
    let router = db_app(&test_db, false);
    let (cookie, _csrf) = signed_in(&router).await;
    let (status, _, body) = send(&router, "GET", "/ui/settings", None, Some(&cookie), "").await;
    assert_eq!(status, StatusCode::OK);
    assert!(!body.contains("YouTube account"), "hidden without a secret");
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn paste_test_and_remove_through_the_settings_page() {
    let test_db = TestDb::new().await;
    let router = db_app(&test_db, true);
    let (cookie, csrf) = signed_in(&router).await;

    let (status, _, body) = send(&router, "GET", "/ui/settings", None, Some(&cookie), "").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("YouTube account"), "the section is shown");
    assert!(body.contains("Never upload cookies for an account you care about keeping."));
    assert!(body.contains("No cookies stored."));

    // A paste without sign-in cookies is refused with the reason.
    let form = format!("cookies={}&csrf={csrf}", encode("PREF=only-pref"));
    let (status, _, body) = send(
        &router,
        "POST",
        "/ui/settings/youtube-cookies",
        Some("http://localhost"),
        Some(&cookie),
        &form,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("These sign-in cookies are missing"), "{body}");
    assert!(!body.contains("only-pref"), "no value echoed");

    // A cookies.txt export is stored; the value never shows.
    let export = format!(
        ".youtube.com\tTRUE\t/\tTRUE\t0\tSAPISID\t{SECRET_VALUE}\n.youtube.com\tTRUE\t/\tTRUE\t0\tSID\tsid-value\n"
    );
    let form = format!("cookies={}&csrf={csrf}", encode(&export));
    let (status, _, body) = send(
        &router,
        "POST",
        "/ui/settings/youtube-cookies",
        Some("http://localhost"),
        Some(&cookie),
        &form,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("Cookies saved."), "{body}");
    assert!(body.contains("Not tested yet."));
    assert!(
        !body.contains(SECRET_VALUE),
        "the cookie never appears on a page"
    );

    // Test: working, then rate limited.
    let form = format!("csrf={csrf}");
    let (_, _, body) = send(
        &router,
        "POST",
        "/ui/settings/youtube-cookies/test",
        Some("http://localhost"),
        Some(&cookie),
        &form,
    )
    .await;
    assert!(
        body.contains("Working: YouTube played the test video as you."),
        "{body}"
    );
    let (_, _, body) = send(
        &router,
        "POST",
        "/ui/settings/youtube-cookies/test",
        Some("http://localhost"),
        Some(&cookie),
        &form,
    )
    .await;
    assert!(body.contains("before testing again"), "{body}");

    // Remove.
    let (_, _, body) = send(
        &router,
        "POST",
        "/ui/settings/youtube-cookies/remove",
        Some("http://localhost"),
        Some(&cookie),
        &form,
    )
    .await;
    assert!(body.contains("Cookies removed."), "{body}");
    assert!(body.contains("No cookies stored."));

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn cookie_forms_check_origin_and_csrf() {
    let test_db = TestDb::new().await;
    let router = db_app(&test_db, true);
    let (cookie, csrf) = signed_in(&router).await;
    let form = format!("cookies={}&csrf={csrf}", encode("SAPISID=good; SID=s"));
    let (status, _, body) = send(
        &router,
        "POST",
        "/ui/settings/youtube-cookies",
        Some("http://evil.example"),
        Some(&cookie),
        &form,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body, CROSS_SITE);
    let form = format!("cookies={}&csrf=wrong", encode("SAPISID=good; SID=s"));
    let (status, _, body) = send(
        &router,
        "POST",
        "/ui/settings/youtube-cookies",
        Some("http://localhost"),
        Some(&cookie),
        &form,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body, INVALID_CSRF);
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn a_walled_video_is_retried_as_the_signed_in_viewer() {
    use std::sync::atomic::Ordering;
    let test_db = TestDb::new().await;
    let router = db_app(&test_db, true);
    let path = format!("/x/dash/{AGE_WALLED_VIDEO}.mpd");

    // Anonymous: the guest refusal, no signed-in fetch.
    let before = SIGNED_IN_FETCHES_OF_WALLED.load(Ordering::SeqCst);
    let (status, _, _) = send(&router, "GET", &path, None, None, "").await;
    assert_eq!(
        status,
        StatusCode::INTERNAL_SERVER_ERROR,
        "the original refusal"
    );
    assert_eq!(SIGNED_IN_FETCHES_OF_WALLED.load(Ordering::SeqCst), before);

    // Signed in through the web UI but no stored cookies: still no retry.
    let (cookie, csrf) = signed_in(&router).await;
    let (status, _, _) = send(&router, "GET", &path, None, Some(&cookie), "").await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(SIGNED_IN_FETCHES_OF_WALLED.load(Ordering::SeqCst), before);

    // With stored cookies the web session's own cookies are tried once
    // (the stub's signed-in answer has no SABR inputs, so the viewer still
    // gets the refusal, as the clear age message since age-message-1).
    let form = format!("cookies={}&csrf={csrf}", encode("SAPISID=good; SID=s"));
    send(
        &router,
        "POST",
        "/ui/settings/youtube-cookies",
        Some("http://localhost"),
        Some(&cookie),
        &form,
    )
    .await;
    let (status, _, body) = send(&router, "GET", &path, None, Some(&cookie), "").await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{body}");
    assert!(body.contains(api::AGE_RESTRICTED_MESSAGE), "{body}");
    assert_eq!(
        SIGNED_IN_FETCHES_OF_WALLED.load(Ordering::SeqCst),
        before + 1,
        "exactly one signed-in fetch, as this viewer"
    );

    test_db.drop_schema().await;
}

/// The watch page retries a bot-walled video once as the viewer with stored
/// cookies (so the player can reach `/x/dash`), never for guests or viewers
/// without cookies, and never for an age wall (the clear age page instead).
#[tokio::test]
#[ignore = "requires test database"]
async fn the_watch_page_retries_a_bot_wall_signed_in() {
    let test_db = TestDb::new().await;
    let router = db_app(&test_db, true);
    let bot = format!("/ui/watch?v={BOT_WALLED_VIDEO}");

    let (status, _, body) = send(&router, "GET", &bot, None, None, "").await;
    assert_eq!(status, StatusCode::BAD_GATEWAY, "guests: the refusal");
    assert!(body.contains("Video is temporarily unavailable"), "{body}");

    let (cookie, csrf) = signed_in(&router).await;
    let (status, _, _) = send(&router, "GET", &bot, None, Some(&cookie), "").await;
    assert_eq!(
        status,
        StatusCode::BAD_GATEWAY,
        "no stored cookies: no retry"
    );

    let form = format!("cookies={}&csrf={csrf}", encode("SAPISID=good; SID=s"));
    send(
        &router,
        "POST",
        "/ui/settings/youtube-cookies",
        Some("http://localhost"),
        Some(&cookie),
        &form,
    )
    .await;
    let (status, _, body) = send(&router, "GET", &bot, None, Some(&cookie), "").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(
        body.contains(BOT_WALLED_TITLE),
        "the signed-in answer renders: {body}"
    );

    let age = format!("/ui/watch?v={AGE_WALLED_VIDEO}");
    let (status, _, body) = send(&router, "GET", &age, None, Some(&cookie), "").await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "the age page, not a retry: {body}"
    );
    assert!(body.contains("Age-restricted video"), "{body}");

    test_db.drop_schema().await;
}

/// fix-kept-streams: the player's `/streams` call takes the same
/// signed-in path as the watch page, and the viewer's own answer is
/// marked private so no shared cache keeps it.
#[tokio::test]
#[ignore = "requires test database"]
async fn streams_for_a_signed_in_viewer_are_their_own_and_private() {
    let test_db = TestDb::new().await;
    let router = db_app(&test_db, true);
    let path = format!("/streams/{BOT_WALLED_VIDEO}");

    let (status, _, _) = send(&router, "GET", &path, None, None, "").await;
    assert_ne!(status, StatusCode::OK, "guests: the refusal");

    let (cookie, csrf) = signed_in(&router).await;
    let form = format!("cookies={}&csrf={csrf}", encode("SAPISID=good; SID=s"));
    send(
        &router,
        "POST",
        "/ui/settings/youtube-cookies",
        Some("http://localhost"),
        Some(&cookie),
        &form,
    )
    .await;
    let (status, headers, body) = send(&router, "GET", &path, None, Some(&cookie), "").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(
        body.contains(BOT_WALLED_TITLE),
        "the signed-in answer: {body}"
    );
    assert_eq!(
        headers[axum::http::header::CACHE_CONTROL],
        "private, no-store",
        "the viewer's own answer is never shared"
    );

    test_db.drop_schema().await;
}

/// key-viewer: an API key is its user, so a service linked with one (a
/// media server) plays through the user's stored YouTube login too; a
/// guest gets the wall.
#[tokio::test]
#[ignore = "requires test database"]
async fn an_api_key_plays_as_its_user() {
    let test_db = TestDb::new().await;
    let router = db_app(&test_db, true);
    let token = register(router.clone(), "alice").await;
    let cookie = format!("rp_session={}", ui_login(&router).await);
    let csrf = csrf_of(cookie.trim_start_matches("rp_session="));
    let form = format!("cookies={}&csrf={csrf}", encode("SAPISID=good; SID=s"));
    send(
        &router,
        "POST",
        "/ui/settings/youtube-cookies",
        Some("http://localhost"),
        Some(&cookie),
        &form,
    )
    .await;
    let (status, value) = post(
        router.clone(),
        "/x/api-keys",
        r#"{"name":"media server"}"#,
        Some(&format!("Bearer {token}")),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "the key is created");
    let key = value["key"].as_str().expect("the full key is returned");

    // The Piped route and the /x/ detail (x-streams-viewer) alike.
    for path in [
        format!("/streams/{BOT_WALLED_VIDEO}"),
        format!("/x/streams/youtube/{BOT_WALLED_VIDEO}"),
    ] {
        let request = Request::get(&path)
            .header(header::HOST, "localhost")
            .header(header::AUTHORIZATION, format!("Key {key}"))
            .body(Body::empty())
            .expect("the request builds");
        let response = router
            .clone()
            .oneshot(request)
            .await
            .expect("the request runs");
        let status = response.status();
        let private = response.headers()[header::CACHE_CONTROL].clone();
        let bytes = to_bytes(response.into_body(), 64 * 1024)
            .await
            .expect("the body reads");
        let body = String::from_utf8_lossy(&bytes);
        assert_eq!(status, StatusCode::OK, "{path}: {body}");
        assert!(
            body.contains(BOT_WALLED_TITLE),
            "{path}: the signed-in answer: {body}"
        );
        assert_eq!(
            private, "private, no-store",
            "{path}: the user's own answer is never shared"
        );

        let (status, _, _) = send(&router, "GET", &path, None, None, "").await;
        assert_ne!(status, StatusCode::OK, "{path}: a guest gets the refusal");
    }

    test_db.drop_schema().await;
}

/// fix-guest-cutoff: after a bot check the rate layer refuses guest fetches
/// for a while (`Throttled`). A viewer with stored cookies is still
/// retried signed in, so their video keeps playing; guests get the refusal.
#[tokio::test]
#[ignore = "requires test database"]
async fn the_guest_cutoff_still_lets_a_signed_in_viewer_play() {
    let test_db = TestDb::new().await;
    let router = db_app(&test_db, true);
    let path = format!("/streams/{GUEST_CUT_OFF_VIDEO}");

    let (status, _, _) = send(&router, "GET", &path, None, None, "").await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "guests wait");

    let (cookie, csrf) = signed_in(&router).await;
    let form = format!("cookies={}&csrf={csrf}", encode("SAPISID=good; SID=s"));
    send(
        &router,
        "POST",
        "/ui/settings/youtube-cookies",
        Some("http://localhost"),
        Some(&cookie),
        &form,
    )
    .await;
    let (status, _, body) = send(&router, "GET", &path, None, Some(&cookie), "").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(
        body.contains(BOT_WALLED_TITLE),
        "the signed-in answer: {body}"
    );

    let watch = format!("/ui/watch?v={GUEST_CUT_OFF_VIDEO}");
    let (status, _, body) = send(&router, "GET", &watch, None, Some(&cookie), "").await;
    assert_eq!(status, StatusCode::OK, "the watch page too: {body}");

    test_db.drop_schema().await;
}

/// fix-wall-plain: after a guest refusal the signed-in answer is used even
/// when SABR is not (here it has no SABR inputs): the plain manifest of the
/// viewer's own links, instead of the guest refusal.
#[tokio::test]
#[ignore = "requires test database"]
async fn a_walled_manifest_falls_back_to_the_signed_in_plain_links() {
    let test_db = TestDb::new().await;
    let router = db_app(&test_db, true);
    let path = format!("/x/dash/{GUEST_CUT_OFF_VIDEO}.mpd");
    let (cookie, csrf) = signed_in(&router).await;
    let form = format!("cookies={}&csrf={csrf}", encode("SAPISID=good; SID=s"));
    send(
        &router,
        "POST",
        "/ui/settings/youtube-cookies",
        Some("http://localhost"),
        Some(&cookie),
        &form,
    )
    .await;
    let (status, _, body) = send(&router, "GET", &path, None, Some(&cookie), "").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body.contains("<MPD"), "a manifest: {body}");
    assert!(
        body.contains("/proxy/videoplayback"),
        "of proxied links: {body}"
    );
    test_db.drop_schema().await;
}

/// Signs `username` (registered with the shared password) in through the
/// web form and saves good YouTube cookies for them; the session cookie.
async fn signed_in_with_cookies(router: &Router, username: &str) -> String {
    register(router.clone(), username).await;
    let login = format!("username={username}&password=correct+horse+battery");
    let (status, headers, _) = send(
        router,
        "POST",
        "/ui/login",
        Some("http://localhost"),
        None,
        &login,
    )
    .await;
    assert_eq!(status, StatusCode::SEE_OTHER, "{username} signs in");
    let token = set_cookie_token(&headers);
    let cookie = format!("rp_session={token}");
    let form = format!(
        "cookies={}&csrf={}",
        encode("SAPISID=good; SID=s"),
        csrf_of(&token)
    );
    send(
        router,
        "POST",
        "/ui/settings/youtube-cookies",
        Some("http://localhost"),
        Some(&cookie),
        &form,
    )
    .await;
    cookie
}

/// decisions-f2: the watch page's signed-in answer is handed to the same
/// viewer's manifest request, which then asks YouTube no second time; a
/// guest or another viewer never gets it, and it is used once.
#[tokio::test]
#[ignore = "requires test database"]
async fn the_watch_page_hands_its_answer_to_the_same_viewers_manifest() {
    let test_db = TestDb::new().await;
    let router = db_app(&test_db, true);
    let alice = signed_in_with_cookies(&router, "alice").await;
    let bob = signed_in_with_cookies(&router, "bob").await;
    let fetches = || SIGNED_IN_FETCHES_OF_HANDOFF.load(std::sync::atomic::Ordering::SeqCst);
    let before = fetches();
    let watch = format!("/ui/watch?v={HANDOFF_VIDEO}");
    let dash = format!("/x/dash/{HANDOFF_VIDEO}.mpd");

    let (status, _, body) = send(&router, "GET", &watch, None, Some(&alice), "").await;
    assert_eq!(status, StatusCode::OK, "the watch page: {body}");
    assert_eq!(fetches(), before + 1, "the page fetched signed in");

    let (status, _, _) = send(&router, "GET", &dash, None, None, "").await;
    assert_ne!(status, StatusCode::OK, "a guest gets the refusal");
    assert_eq!(fetches(), before + 1, "and nothing signed in");

    let (status, _, body) = send(&router, "GET", &dash, None, Some(&bob), "").await;
    assert_eq!(status, StatusCode::OK, "bob's manifest: {body}");
    assert_eq!(fetches(), before + 2, "bob is fetched as himself");

    let (status, _, body) = send(&router, "GET", &dash, None, Some(&alice), "").await;
    assert_eq!(status, StatusCode::OK, "alice's manifest: {body}");
    assert!(body.contains("<MPD"), "a manifest: {body}");
    assert_eq!(fetches(), before + 2, "alice's came from her watch page");

    let (status, _, _) = send(&router, "GET", &dash, None, Some(&alice), "").await;
    assert_eq!(status, StatusCode::OK, "alice asks again");
    assert_eq!(fetches(), before + 3, "a handed answer is used once");

    test_db.drop_schema().await;
}

/// fix-resume-refetch: after a pause the player loads the manifest again;
/// the same viewer's earlier signed-in answer for the video is reused,
/// so YouTube is not asked for it again (it refused such repeats live).
/// Another viewer is still fetched as themselves, and a guest gets
/// nothing of it.
#[tokio::test]
#[ignore = "requires test database"]
async fn a_resumed_video_reuses_the_viewers_earlier_answer() {
    let test_db = TestDb::new().await;
    let router = db_app(&test_db, true);
    let alice = signed_in_with_cookies(&router, "alice").await;
    let bob = signed_in_with_cookies(&router, "bob").await;
    let fetches = || common::SIGNED_IN_FETCHES_OF_RESUME.load(std::sync::atomic::Ordering::SeqCst);
    let before = fetches();
    let dash = format!("/x/dash/{}.mpd", common::RESUME_VIDEO);
    let streams = format!("/streams/{}", common::RESUME_VIDEO);

    let (status, _, body) = send(&router, "GET", &dash, None, Some(&alice), "").await;
    assert_eq!(status, StatusCode::OK, "alice's first manifest: {body}");
    assert_eq!(fetches(), before + 1, "fetched signed in once");

    for _ in 0..2 {
        let (status, _, body) = send(&router, "GET", &dash, None, Some(&alice), "").await;
        assert_eq!(
            status,
            StatusCode::OK,
            "alice's manifest after a pause: {body}"
        );
        assert!(body.contains("<MPD"), "a manifest: {body}");
    }
    let (status, _, body) = send(&router, "GET", &streams, None, Some(&alice), "").await;
    assert_eq!(status, StatusCode::OK, "alice's streams: {body}");
    assert_eq!(
        fetches(),
        before + 1,
        "no second request for the same video"
    );

    let (status, _, _) = send(&router, "GET", &dash, None, None, "").await;
    assert_ne!(status, StatusCode::OK, "a guest gets the refusal");

    let (status, _, body) = send(&router, "GET", &dash, None, Some(&bob), "").await;
    assert_eq!(status, StatusCode::OK, "bob's manifest: {body}");
    assert_eq!(fetches(), before + 2, "bob is fetched as himself");

    test_db.drop_schema().await;
}

/// Posts one player event to `/x/watch-report` as JSON.
async fn report(
    router: &Router,
    origin: Option<&str>,
    cookie: Option<&str>,
    body: &str,
) -> StatusCode {
    let mut builder = Request::builder()
        .method("POST")
        .uri("/x/watch-report")
        .header(header::HOST, "localhost")
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(origin) = origin {
        builder = builder.header(header::ORIGIN, origin);
    }
    if let Some(cookie) = cookie {
        builder = builder.header(header::COOKIE, cookie);
    }
    let request = builder
        .body(Body::from(body.to_owned()))
        .expect("the request builds");
    router
        .clone()
        .oneshot(request)
        .await
        .expect("the request succeeds")
        .status()
}

/// The reports sent so far, waiting briefly for the background send.
async fn sent_reports(at_least: usize) -> Vec<(String, String)> {
    for _ in 0..50 {
        let sent = common::SENT_WATCH_REPORTS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        if sent.len() >= at_least {
            return sent;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    common::SENT_WATCH_REPORTS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

/// yt-watch-reports: a viewer who watches signed in has the player's
/// events turned into YouTube's playback report, sent as their account;
/// a page from another site cannot report for them, and a guest's events
/// send nothing.
#[tokio::test]
#[ignore = "requires test database"]
async fn a_signed_in_viewer_reports_watching() {
    let test_db = TestDb::new().await;
    let router = db_app(&test_db, true);
    let play =
        format!(r#"{{"videoId":"{BOT_WALLED_VIDEO}","event":"play","position":0,"volume":80}}"#);

    // A guest: accepted, nothing sent.
    let status = report(&router, Some("http://localhost"), None, &play).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (cookie, csrf) = signed_in(&router).await;
    let form = format!("cookies={}&csrf={csrf}", encode("SAPISID=good; SID=s"));
    send(
        &router,
        "POST",
        "/ui/settings/youtube-cookies",
        Some("http://localhost"),
        Some(&cookie),
        &form,
    )
    .await;
    // Before the video was fetched signed in, there is nothing to report.
    let status = report(&router, Some("http://localhost"), Some(&cookie), &play).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(
        sent_reports(0).await.is_empty(),
        "no report without an offer"
    );

    let bot = format!("/ui/watch?v={BOT_WALLED_VIDEO}");
    let (status, _, body) = send(&router, "GET", &bot, None, Some(&cookie), "").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(
        body.contains(r#"data-watch-reports="1""#),
        "a page fetched signed in asks the player to report: {body}"
    );
    assert!(
        !body.contains("api/stats"),
        "the report URLs never reach the page: {body}"
    );

    // Another site's page posting with the viewer's cookie is refused.
    let status = report(&router, Some("https://evil.example"), Some(&cookie), &play).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let status = report(&router, None, Some(&cookie), &play).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "no Origin, no Referer");
    let bad = r#"{"videoId":"x","event":"play","position":0}"#;
    let status = report(&router, Some("http://localhost"), Some(&cookie), bad).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "an invalid video id");

    let status = report(&router, Some("http://localhost"), Some(&cookie), &play).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let sent = sent_reports(1).await;
    assert_eq!(sent.len(), 1, "the playback report, once");
    let (url, sapisid) = &sent[0];
    assert!(
        url.starts_with(common::STUB_PLAYBACK_REPORT),
        "the offered URL with the report's parameters added: {url}"
    );
    assert!(url.contains("cpn=stub-cpn-0123456"), "{url}");
    assert!(url.contains("volume=80"), "{url}");
    assert_eq!(sapisid, "good", "sent as the viewer's own account");

    test_db.drop_schema().await;
}
