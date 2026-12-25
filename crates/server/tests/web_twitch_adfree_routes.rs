//! Route tests for ad-free Twitch viewing (twitch-adfree-1): the settings
//! section (only with a sealing key), storing a token after Twitch accepts
//! it (bad input never reaches Twitch, a refused token is not stored, the
//! page never shows the token), live playback requested with the viewer's
//! token (and only theirs), the anonymous fallback when Twitch refuses it,
//! and removal. Twitch is a local stub that records request heads.

mod common;

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Request, StatusCode, header};
use db::TestDb;
use serde_json::json;
use server::app::build_api_state;
use server::server_config::ServerConfig;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tower::ServiceExt;

use common::accounts::{delete_text, get_json, put, register};

const ORIGIN: &str = "http://localhost";
/// A fake session token (Twitch's are 30 lowercase letters and digits).
const TOKEN: &str = "faketoken0123456789abcdefghijk";
const CDN: &str = "https://video-weaver.test00.hls.ttvnw.net";

/// A Twitch stand-in: canned replies in order, every request head kept.
#[derive(Clone)]
struct Stub {
    endpoint: String,
    replies: Arc<Mutex<VecDeque<(u16, String)>>>,
    heads: Arc<Mutex<Vec<String>>>,
}

impl Stub {
    async fn start() -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("the stub binds");
        let endpoint = format!("http://{}", listener.local_addr().expect("addr"));
        let stub = Self {
            endpoint,
            replies: Arc::default(),
            heads: Arc::default(),
        };
        let serving = stub.clone();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let serving = serving.clone();
                tokio::spawn(async move {
                    let head = read_head(&mut socket).await;
                    serving.heads.lock().expect("heads").push(head);
                    let (status, body) = serving
                        .replies
                        .lock()
                        .expect("replies")
                        .pop_front()
                        .unwrap_or((500, String::new()));
                    let content_type = if body.starts_with("#EXTM3U") {
                        "application/vnd.apple.mpegurl"
                    } else {
                        "application/json"
                    };
                    let reply = format!(
                        "HTTP/1.1 {status} X\r\ncontent-type: {content_type}\r\n\
                         content-length: {}\r\nconnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = socket.write_all(reply.as_bytes()).await;
                    let _ = socket.shutdown().await;
                });
            }
        });
        stub
    }

    fn reply(&self, status: u16, body: impl Into<String>) {
        self.replies
            .lock()
            .expect("replies")
            .push_back((status, body.into()));
    }

    fn heads(&self) -> Vec<String> {
        self.heads.lock().expect("heads").clone()
    }

    fn source(&self) -> api::TwitchSource {
        api::TwitchSource::new(
            reqwest::Client::new(),
            url::Url::parse(&format!("{}/gql", self.endpoint)).expect("url"),
        )
        .with_usher_base(url::Url::parse(&format!("{}/usher/", self.endpoint)).expect("url"))
    }
}

async fn read_head(socket: &mut tokio::net::TcpStream) -> String {
    let mut request = Vec::new();
    let mut buf = [0_u8; 2048];
    loop {
        let read = socket.read(&mut buf).await.unwrap_or(0);
        if read == 0 {
            break;
        }
        request.extend_from_slice(&buf[..read]);
        let Some(end) = request.windows(4).position(|w| w == b"\r\n\r\n") else {
            continue;
        };
        let head = String::from_utf8_lossy(&request[..end]).to_ascii_lowercase();
        let declared = head
            .lines()
            .find_map(|line| line.strip_prefix("content-length:")?.trim().parse().ok())
            .unwrap_or(0_usize);
        if request.len() >= end + 4 + declared {
            return head;
        }
    }
    String::from_utf8_lossy(&request).to_ascii_lowercase()
}

fn live_token_answer() -> String {
    json!({ "data": {
        "streamPlaybackAccessToken": { "value": "{\"token\":\"abc\"}", "signature": "sig42" },
        "user": { "id": "1", "displayName": "chan", "login": "chan",
                  "stream": { "id": "9", "title": "t", "createdAt": "2026-11-24T09:00:00Z",
                              "viewersCount": 1, "type": "live" } } },
        "errors": [] })
    .to_string()
}

fn master() -> String {
    format!(
        "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=4000000,RESOLUTION=1280x720,CODECS=\"avc1.640028,mp4a.40.2\"\n\
         {CDN}/v1/playlist/x.m3u8\n"
    )
}

fn app(test_db: &TestDb, stub: &Stub, with_key: bool) -> Router {
    let mut config = ServerConfig::default();
    config.accounts.registration_enabled = true;
    let mut state = build_api_state(
        &config,
        common::StubExtractor,
        relay::RelayConfig::default(),
        Some(test_db.db().clone()),
    );
    state.twitch = Arc::new(stub.source());
    let key = with_key.then(|| db::TokenKey::derive("test-secret", db::TWITCH_SESSION_KEY_DOMAIN));
    let state = state.with_twitch_sessions(api::TwitchSessions::new(key));
    api::router(state.clone()).merge(web::router(state))
}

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

async fn signed_in(router: &Router, name: &str) -> (String, String) {
    register(router.clone(), name).await;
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

fn authed(head: &str) -> bool {
    head.contains(&format!("authorization: oauth {TOKEN}"))
}

#[tokio::test]
#[ignore = "requires test database"]
async fn the_section_needs_a_sealing_key() {
    let test_db = TestDb::new().await;
    let stub = Stub::start().await;
    let off = app(&test_db, &stub, false);
    let (cookie, _) = signed_in(&off, "alice").await;
    let (_, _, page) = send(&off, "GET", "/ui/settings", Some(&cookie), "").await;
    assert!(!page.contains("Twitch ad-free viewing"));
    let on = app(&test_db, &stub, true);
    let (_, _, page) = send(&on, "GET", "/ui/settings", Some(&cookie), "").await;
    assert!(page.contains("Twitch ad-free viewing"), "{page}");
    assert!(page.contains("full access to your Twitch account"));
    assert!(page.contains(r#"type="password" name="token""#));
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn store_checks_with_twitch_and_never_shows_the_token() {
    let test_db = TestDb::new().await;
    let stub = Stub::start().await;
    let router = app(&test_db, &stub, true);
    let (cookie, csrf) = signed_in(&router, "alice").await;
    let post = |token: &str| format!("csrf={csrf}&token={token}");

    let (_, _, page) = send(
        &router,
        "POST",
        "/ui/settings/twitch-session",
        Some(&cookie),
        &post("not+a+token"),
    )
    .await;
    assert!(
        page.contains("does not look like a Twitch session token"),
        "{page}"
    );
    assert!(stub.heads().is_empty(), "bad input never reaches Twitch");

    stub.reply(401, "{}");
    let (_, _, page) = send(
        &router,
        "POST",
        "/ui/settings/twitch-session",
        Some(&cookie),
        &post(TOKEN),
    )
    .await;
    assert!(page.contains("Twitch did not accept that token"), "{page}");
    assert!(!page.contains("Saved for"));

    stub.reply(200, r#"{"data":{"currentUser":{"login":"viewer_one"}}}"#);
    let (_, _, page) = send(
        &router,
        "POST",
        "/ui/settings/twitch-session",
        Some(&cookie),
        &post(&format!("auth-token%3D{TOKEN}")),
    )
    .await;
    assert!(page.contains("Token saved for viewer_one."), "{page}");
    assert!(page.contains("Saved for"));
    assert!(!page.contains(TOKEN), "the token is never echoed");
    assert!(authed(&stub.heads()[1]), "the check sent the token");
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn playback_uses_only_the_viewers_own_token() {
    let test_db = TestDb::new().await;
    let stub = Stub::start().await;
    let router = app(&test_db, &stub, true);
    let (cookie, csrf) = signed_in(&router, "alice").await;
    stub.reply(200, r#"{"data":{"currentUser":{"login":"viewer_one"}}}"#);
    send(
        &router,
        "POST",
        "/ui/settings/twitch-session",
        Some(&cookie),
        &format!("csrf={csrf}&token={TOKEN}"),
    )
    .await;

    // Alice's playback is requested with her token.
    stub.reply(200, live_token_answer());
    stub.reply(200, master());
    let (status, headers, _) =
        send(&router, "GET", "/x/hls/twitch/chan.m3u8", Some(&cookie), "").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::CACHE_CONTROL], "private, no-store");
    let heads = stub.heads();
    assert!(
        authed(&heads[1]),
        "the token request carries alice's session"
    );
    assert!(
        !heads[2].contains("authorization"),
        "the usher fetch carries none"
    );

    // A visitor without a session gets anonymous playback.
    stub.reply(200, live_token_answer());
    stub.reply(200, master());
    let (status, _, _) = send(&router, "GET", "/x/hls/twitch/chan.m3u8", None, "").await;
    assert_eq!(status, StatusCode::OK);
    assert!(!stub.heads()[3].contains("authorization"), "anonymous");

    // Bob (signed in, no token) too.
    let (bob, _) = signed_in(&router, "bob").await;
    stub.reply(200, live_token_answer());
    stub.reply(200, master());
    send(&router, "GET", "/x/hls/twitch/chan.m3u8", Some(&bob), "").await;
    assert!(
        !stub.heads()[5].contains("authorization"),
        "never alice's token"
    );

    // Twitch refusing the token falls back to anonymous playback.
    stub.reply(401, "{}");
    stub.reply(200, live_token_answer());
    stub.reply(200, master());
    let (status, _, _) = send(&router, "GET", "/x/hls/twitch/chan.m3u8", Some(&cookie), "").await;
    assert_eq!(status, StatusCode::OK);
    let heads = stub.heads();
    assert!(authed(&heads[7]), "tried with the token");
    assert!(!heads[8].contains("authorization"), "then anonymously");

    // Removed: anonymous again.
    let (_, _, page) = send(
        &router,
        "POST",
        "/ui/settings/twitch-session/remove",
        Some(&cookie),
        &format!("csrf={csrf}"),
    )
    .await;
    assert!(page.contains("Token removed."), "{page}");
    assert!(!page.contains("Saved for"));
    stub.reply(200, live_token_answer());
    stub.reply(200, master());
    send(&router, "GET", "/x/hls/twitch/chan.m3u8", Some(&cookie), "").await;
    assert!(!stub.heads()[10].contains("authorization"));
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn an_app_stores_and_removes_the_token() {
    const PATH: &str = "/x/twitch/session";
    let test_db = TestDb::new().await;
    let stub = Stub::start().await;
    let router = app(&test_db, &stub, true);
    let auth = register(router.clone(), "alice").await;
    let store = async |token: &str| {
        let body = json!({ "token": token }).to_string();
        put(router.clone(), PATH, &body, Some(&auth)).await
    };

    let (status, answer) = store("not a token").await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{answer}");
    assert!(stub.heads().is_empty(), "bad input never reaches Twitch");
    stub.reply(401, "{}");
    assert_eq!(store(TOKEN).await.0, StatusCode::BAD_REQUEST, "refused");
    stub.reply(500, "");
    assert_eq!(store(TOKEN).await.0, StatusCode::BAD_GATEWAY, "Twitch down");
    let (_, answer) = get_json(router.clone(), PATH, Some(&auth)).await;
    assert_eq!(answer, json!({ "login": null, "savedAt": null }));

    stub.reply(200, r#"{"data":{"currentUser":{"login":"viewer_one"}}}"#);
    let (status, answer) = store(TOKEN).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert_eq!(answer["login"], "viewer_one");
    assert!(answer["savedAt"].is_i64(), "{answer}");
    let (_, stored) = get_json(router.clone(), PATH, Some(&auth)).await;
    assert_eq!(stored, answer);

    let (status, _, _) = delete_text(router.clone(), PATH, "", Some(&auth)).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, answer) = get_json(router.clone(), PATH, Some(&auth)).await;
    assert!(answer["login"].is_null(), "{answer}");

    let off = app(&test_db, &stub, false);
    let (status, _) = get_json(off, PATH, Some(&auth)).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "no sealing key");
    test_db.drop_schema().await;
}
