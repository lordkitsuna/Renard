//! Tests for the OAuth device flow and Helix send: parsers, the poll
//! state machine, refresh and revoke, and the Helix error mapping — all
//! against a local stub, no network.

use std::collections::VecDeque;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use url::Url;

use super::*;

/// A captured OAuth/Helix request: method, path (query stripped), raw
/// body and the Client-Id header.
#[derive(Debug, Clone)]
struct Seen {
    method: String,
    path: String,
    body: String,
    client_id: String,
}

/// A minimal local OAuth stub: replies with canned responses in order and
/// records every request it received.
struct Stub {
    addr: SocketAddr,
    requests: Arc<AtomicUsize>,
    seen: Arc<Mutex<Vec<Seen>>>,
    canned: Arc<Mutex<VecDeque<(u16, String)>>>,
}

impl Stub {
    async fn start() -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("a free port");
        let addr = listener.local_addr().expect("a local address");
        let stub = Self {
            addr,
            requests: Arc::new(AtomicUsize::new(0)),
            seen: Arc::new(Mutex::new(Vec::new())),
            canned: Arc::new(Mutex::new(VecDeque::new())),
        };
        spawn_loop(
            listener,
            Arc::clone(&stub.requests),
            Arc::clone(&stub.seen),
            Arc::clone(&stub.canned),
        );
        stub
    }

    fn push(&self, status: u16, body: &str) {
        self.canned
            .lock()
            .expect("no poisoned locks")
            .push_back((status, body.to_owned()));
    }

    fn url(&self) -> Url {
        Url::parse(&format!("http://{}/", self.addr)).expect("a valid url")
    }

    fn client(&self, client_id: &str) -> TwitchOAuthClient {
        TwitchOAuthClient::new(reqwest::Client::new(), client_id, self.url(), self.url())
    }

    fn request_count(&self) -> usize {
        self.requests.load(Ordering::SeqCst)
    }

    fn seen(&self) -> Vec<Seen> {
        self.seen.lock().expect("no poisoned locks").clone()
    }
}

fn spawn_loop(
    listener: tokio::net::TcpListener,
    requests: Arc<AtomicUsize>,
    seen: Arc<Mutex<Vec<Seen>>>,
    canned: Arc<Mutex<VecDeque<(u16, String)>>>,
) {
    tokio::spawn(async move {
        loop {
            let Ok((socket, _)) = listener.accept().await else {
                return;
            };
            let requests = Arc::clone(&requests);
            let seen = Arc::clone(&seen);
            let canned = Arc::clone(&canned);
            tokio::spawn(async move {
                let _ = serve_one(socket, &requests, &seen, &canned).await;
            });
        }
    });
}

async fn serve_one(
    socket: tokio::net::TcpStream,
    requests: &AtomicUsize,
    seen: &Mutex<Vec<Seen>>,
    canned: &Mutex<VecDeque<(u16, String)>>,
) -> std::io::Result<()> {
    use tokio::io::AsyncWriteExt;
    let mut socket = socket;
    requests.fetch_add(1, Ordering::SeqCst);
    let (head, body) = read_request(&mut socket).await?;
    let first_line = head.lines().next().unwrap_or_default();
    let mut words = first_line.split_whitespace();
    let method = words.next().unwrap_or_default().to_owned();
    let target = words.next().unwrap_or_default();
    let path = target
        .split(['?', '#'])
        .next()
        .unwrap_or_default()
        .to_owned();
    let client_id = head
        .lines()
        .find_map(|line| {
            line.to_ascii_lowercase()
                .strip_prefix("client-id: ")
                .map(|rest| rest.trim().to_owned())
        })
        .unwrap_or_default();
    let entry = Seen {
        method,
        path,
        body,
        client_id,
    };
    match seen.lock() {
        Ok(mut seen) => seen.push(entry),
        Err(poisoned) => poisoned.into_inner().push(entry),
    }
    let popped = match canned.lock() {
        Ok(mut canned) => canned.pop_front(),
        Err(poisoned) => poisoned.into_inner().pop_front(),
    };
    let (status, response_body) = popped.unwrap_or((500, "{}".to_owned()));
    let reason = match status {
        200 => "OK",
        201 => "Created",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        429 => "Too Many Requests",
        _ => "Internal Server Error",
    };
    let response = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\n\
             Content-Length: {}\r\nConnection: close\r\n\r\n{response_body}",
        response_body.len()
    );
    socket.write_all(response.as_bytes()).await?;
    socket.shutdown().await
}

/// Reads one HTTP request and returns its head plus body.
async fn read_request(socket: &mut tokio::net::TcpStream) -> std::io::Result<(String, String)> {
    use tokio::io::AsyncReadExt;
    let mut buf: Vec<u8> = Vec::new();
    let mut tmp = [0u8; 4096];
    loop {
        if let Some(head_end) = buf.windows(4).position(|w| w == b"\r\n\r\n").map(|p| p + 4) {
            let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
            let length = head
                .lines()
                .find_map(|line| {
                    line.to_ascii_lowercase()
                        .strip_prefix("content-length: ")
                        .and_then(|rest| rest.trim().parse::<usize>().ok())
                })
                .unwrap_or(0);
            if buf.len() >= head_end + length {
                let body = String::from_utf8_lossy(&buf[head_end..head_end + length]).into_owned();
                return Ok((head, body));
            }
        }
        let read = socket.read(&mut tmp).await?;
        if read == 0 {
            return Ok((String::from_utf8_lossy(&buf).into_owned(), String::new()));
        }
        buf.extend_from_slice(&tmp[..read]);
    }
}

/// A token-endpoint success body.
fn token_body(access: &str, refresh: Option<&str>, scope: &str) -> String {
    let mut value = serde_json::json!({
        "access_token": access,
        "expires_in": 3600,
        "refresh_token": refresh,
        "scope": scope,
        "token_type": "bearer",
    });
    if refresh.is_none() {
        value
            .as_object_mut()
            .expect("an object")
            .remove("refresh_token");
    }
    value.to_string()
}

#[tokio::test]
async fn start_device_posts_client_and_scope_and_parses_the_flow() {
    let stub = Stub::start().await;
    stub.push(
        200,
        r#"{"device_code":"dc-secret","user_code":"ABCD-1234",
           "verification_uri":"https://id.twitch.tv/activate","expires_in":900,"interval":5}"#,
    );
    let flow = stub
        .client("cid-public")
        .start_device()
        .await
        .expect("the flow starts");
    assert_eq!(flow.user_code, "ABCD-1234", "the user code is shown");
    assert_eq!(flow.verification_uri, "https://id.twitch.tv/activate");
    assert_eq!(flow.expires_in, Duration::from_secs(900));
    assert_eq!(flow.interval, Duration::from_secs(5));
    assert_eq!(flow.device_code, "dc-secret", "the device code is returned");
    let seen = stub.seen();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].method, "POST");
    assert_eq!(seen[0].path, "/oauth2/device");
    assert_eq!(seen[0].client_id, "cid-public");
    let pairs: Vec<(String, String)> = url::form_urlencoded::parse(seen[0].body.as_bytes())
        .map(|(k, v)| (k.into(), v.into()))
        .collect();
    assert!(pairs.contains(&("client_id".to_owned(), "cid-public".to_owned())));
    assert!(
        pairs.contains(&("scopes".to_owned(), CHAT_SEND_SCOPE.to_owned())),
        "only the chat-send scope is requested: {pairs:?}"
    );
}

#[tokio::test]
async fn poll_walks_pending_slow_down_to_authorized() {
    let stub = Stub::start().await;
    stub.push(400, r#"{"error":"authorization_pending","status":400}"#);
    stub.push(400, r#"{"error":"slow_down","interval":10,"status":400}"#);
    stub.push(200, &token_body("at-1", Some("rt-1"), "user:write:chat"));
    let client = stub.client("cid");
    let pending = client.poll_device("dc").await.expect("pending ok");
    assert!(
        matches!(pending, DevicePoll::Pending { interval } if interval == Duration::from_secs(5)),
        "{pending:?}"
    );
    let slow = client.poll_device("dc").await.expect("slow ok");
    assert!(
        matches!(slow, DevicePoll::SlowDown { interval } if interval == Duration::from_secs(10)),
        "{slow:?}"
    );
    let done = client.poll_device("dc").await.expect("authorized ok");
    let DevicePoll::Authorized(tokens) = done else {
        panic!("expected Authorized, got {done:?}");
    };
    assert_eq!(tokens.access_token, "at-1");
    assert_eq!(tokens.refresh_token.as_deref(), Some("rt-1"));
    assert_eq!(tokens.scopes, vec!["user:write:chat".to_string()]);
    assert!(
        tokens.expires_at > SystemTime::now(),
        "the token is future-dated"
    );
    let seen = stub.seen();
    assert_eq!(
        seen[2].path, "/oauth2/token",
        "the poll hits the token endpoint"
    );
    assert!(
        seen[2]
            .body
            .contains("grant_type=urn%3Aietf%3Aparams%3Aoauth%3Agrant-type%3Adevice_code"),
        "the device grant is used"
    );
}

#[tokio::test]
async fn poll_reads_the_code_from_twitchs_message_field() {
    let stub = Stub::start().await;
    stub.push(400, r#"{"status":400,"message":"authorization_pending"}"#);
    stub.push(
        400,
        r#"{"error":"Bad Request","status":400,"message":"slow_down"}"#,
    );
    let client = stub.client("cid");
    let pending = client.poll_device("dc").await.expect("pending ok");
    assert!(
        matches!(pending, DevicePoll::Pending { .. }),
        "the documented Twitch shape is pending: {pending:?}"
    );
    let slow = client.poll_device("dc").await.expect("slow ok");
    assert!(
        matches!(slow, DevicePoll::SlowDown { .. }),
        "a code in message wins over a generic error: {slow:?}"
    );
}

#[tokio::test]
async fn refresh_with_twitchs_invalid_refresh_token_answer_demands_a_relink() {
    let stub = Stub::start().await;
    stub.push(
        400,
        r#"{"error":"Bad Request","status":400,"message":"Invalid refresh token"}"#,
    );
    let error = stub
        .client("cid")
        .refresh("rt-dead")
        .await
        .expect_err("the refresh is refused");
    assert!(matches!(error, TwitchOAuthError::RelinkRequired), "{error}");
}

#[tokio::test]
async fn poll_reports_expired_and_denied() {
    let stub = Stub::start().await;
    stub.push(400, r#"{"error":"expired_token","status":400}"#);
    stub.push(400, r#"{"error":"access_denied","status":400}"#);
    let client = stub.client("cid");
    let expired = client.poll_device("dc").await.expect("expired ok");
    assert!(matches!(expired, DevicePoll::Expired), "{expired:?}");
    let denied = client.poll_device("dc").await.expect("denied ok");
    assert!(matches!(denied, DevicePoll::Denied), "{denied:?}");
}

#[tokio::test]
async fn poll_rejects_unusable_device_code_without_leaking_input() {
    let stub = Stub::start().await;
    stub.push(400, r#"{"error":"unsupported_grant_type","status":400}"#);
    let error = stub
        .client("cid")
        .poll_device("super-secret-device-code")
        .await
        .expect_err("an unknown grant fails");
    assert!(matches!(error, TwitchOAuthError::Transport), "{error}");
    assert!(
        !error.to_string().contains("super-secret"),
        "the device code never appears in the error: {error}"
    );
}

#[tokio::test]
async fn refresh_returns_new_tokens() {
    let stub = Stub::start().await;
    stub.push(200, &token_body("at-2", Some("rt-2"), "user:write:chat"));
    let tokens = stub
        .client("cid")
        .refresh("rt-1")
        .await
        .expect("the refresh succeeds");
    assert_eq!(tokens.access_token, "at-2");
    assert_eq!(tokens.refresh_token.as_deref(), Some("rt-2"));
    let seen = stub.seen();
    assert_eq!(seen[0].path, "/oauth2/token");
    assert!(seen[0].body.contains("grant_type=refresh_token"));
    assert!(seen[0].body.contains("refresh_token=rt-1"));
}

#[tokio::test]
async fn refresh_with_invalid_grant_demands_a_relink() {
    let stub = Stub::start().await;
    stub.push(400, r#"{"error":"invalid_grant","status":400}"#);
    let error = stub
        .client("cid")
        .refresh("rt-dead")
        .await
        .expect_err("the refresh is refused");
    assert!(matches!(error, TwitchOAuthError::RelinkRequired), "{error}");
}

#[tokio::test]
async fn refresh_with_empty_token_never_hits_the_network() {
    let stub = Stub::start().await;
    let error = stub
        .client("cid")
        .refresh("")
        .await
        .expect_err("an empty refresh token is refused");
    assert!(matches!(error, TwitchOAuthError::InvalidInput), "{error}");
    assert_eq!(stub.request_count(), 0, "nothing is sent for empty input");
}

#[tokio::test]
async fn validate_returns_account_and_scopes() {
    let stub = Stub::start().await;
    stub.push(
        200,
        r#"{"client_id":"cid","login":"linker","scopes":["user:write:chat"],"expires_in":3600,"user_id":"12345"}"#,
    );
    let checked = stub
        .client("cid")
        .validate("at-1")
        .await
        .expect("the token validates");
    assert_eq!(checked.user_id, "12345");
    assert_eq!(checked.login, "linker");
    assert_eq!(checked.scopes, vec!["user:write:chat".to_string()]);
    assert_eq!(checked.expires_in, Some(Duration::from_secs(3600)));
    let seen = stub.seen();
    assert_eq!(seen[0].method, "GET");
    assert_eq!(seen[0].path, "/oauth2/validate");
}

#[tokio::test]
async fn validate_rejected_token_demands_a_relink() {
    let stub = Stub::start().await;
    stub.push(401, r#"{"error":"invalid_token","status":401}"#);
    let error = stub
        .client("cid")
        .validate("at-dead")
        .await
        .expect_err("the token is revoked");
    assert!(matches!(error, TwitchOAuthError::TokenExpired), "{error}");
}

#[tokio::test]
async fn revoke_posts_the_refresh_token() {
    let stub = Stub::start().await;
    stub.push(200, "{}");
    stub.client("cid")
        .revoke("rt-1")
        .await
        .expect("the revoke succeeds");
    let seen = stub.seen();
    assert_eq!(seen[0].path, "/oauth2/revoke");
    assert!(seen[0].body.contains("token=rt-1"));
}

#[tokio::test]
async fn revoke_accepts_an_empty_success_and_reports_a_refusal() {
    let stub = Stub::start().await;
    stub.push(200, "");
    stub.push(400, r#"{"status":400,"message":"Invalid token"}"#);
    let client = stub.client("cid");
    client
        .revoke("rt-1")
        .await
        .expect("an empty 200 is a successful revoke");
    let error = client
        .revoke("rt-2")
        .await
        .expect_err("a refused revoke is an error");
    assert!(matches!(error, TwitchOAuthError::Transport), "{error}");
}

#[tokio::test]
async fn send_posts_to_helix_and_returns_the_receipt() {
    let stub = Stub::start().await;
    stub.push(
        201,
        r#"{"data":[{"is_sent":true,"message_id":"m1","msg_broadcaster_user_id":"222"}]}"#,
    );
    let receipt = stub
        .client("cid")
        .send(
            "at-1",
            &SendTarget {
                broadcaster_id: "222".to_owned(),
                sender_id: "111".to_owned(),
            },
            "hello world",
        )
        .await
        .expect("the send succeeds");
    assert_eq!(receipt.message_id, "m1");
    assert!(receipt.categories.is_empty());
    let seen = stub.seen();
    assert_eq!(seen[0].method, "POST");
    assert_eq!(seen[0].path, "/helix/chat/messages");
    assert!(
        seen[0].body.contains("hello world"),
        "the message body is sent"
    );
}

#[tokio::test]
async fn send_reports_dropped_messages_with_categories() {
    let stub = Stub::start().await;
    stub.push(
        202,
        r#"{"data":[{"is_sent":false,"message_id":"m2","drop_reason":{"categories":["profanity"]}}]}"#,
    );
    let error = stub
        .client("cid")
        .send(
            "at-1",
            &SendTarget {
                broadcaster_id: "222".to_owned(),
                sender_id: "111".to_owned(),
            },
            "bad word",
        )
        .await
        .expect_err("a held message fails");
    assert!(
        matches!(&error, TwitchOAuthError::Dropped { categories } if categories == &vec!["profanity".to_owned()]),
        "{error}"
    );
}

#[tokio::test]
async fn send_maps_helix_statuses() {
    let cases: [(u16, &str); 4] = [
        (401, r#"{"error":"unauthorized","status":401}"#),
        (
            403,
            r#"{"error":"forbidden","status":403,"message":"Missing scope"}"#,
        ),
        (400, r#"{"error":"bad request","status":400}"#),
        (429, r#"{"error":"rate limited","status":429}"#),
    ];
    for (status, body) in cases {
        let stub = Stub::start().await;
        stub.push(status, body);
        let error = stub
            .client("cid")
            .send(
                "at-1",
                &SendTarget {
                    broadcaster_id: "222".to_owned(),
                    sender_id: "111".to_owned(),
                },
                "hi",
            )
            .await
            .expect_err("the error status fails");
        match status {
            401 => assert!(matches!(error, TwitchOAuthError::TokenExpired), "{error}"),
            403 | 400 => {
                assert!(
                    matches!(&error, TwitchOAuthError::Forbidden { reason } if !reason.is_empty()),
                    "{error}"
                )
            }
            _ => assert!(matches!(error, TwitchOAuthError::Throttled), "{error}"),
        }
    }
}

#[tokio::test]
async fn send_refuses_empty_input_without_network() {
    let stub = Stub::start().await;
    let target = SendTarget {
        broadcaster_id: "222".to_owned(),
        sender_id: "111".to_owned(),
    };
    let error = stub
        .client("cid")
        .send("at-1", &target, "")
        .await
        .expect_err("empty text is refused");
    assert!(matches!(error, TwitchOAuthError::InvalidInput), "{error}");
    assert_eq!(stub.request_count(), 0, "nothing is sent for empty input");
}

#[tokio::test]
async fn malformed_json_is_a_transport_error() {
    let stub = Stub::start().await;
    stub.push(200, "not json at all");
    let error = stub
        .client("cid")
        .start_device()
        .await
        .expect_err("a broken body fails");
    assert!(matches!(error, TwitchOAuthError::Transport), "{error}");
}

#[test]
fn client_id_override_replaces_the_default_shape() {
    let client = TwitchOAuthClient::new(
        reqwest::Client::new(),
        "override-id",
        Url::parse(IDENTITY_BASE).expect("a valid url"),
        Url::parse(HELIX_BASE).expect("a valid url"),
    );
    assert_eq!(client.client_id(), "override-id");
    assert!(
        !TWITCH_APP_CLIENT_ID.is_empty(),
        "the app id constant is set"
    );
}

#[test]
fn debug_output_hides_tokens_and_device_codes() {
    let tokens = TokenSet {
        access_token: "fake-access-value".to_owned(),
        refresh_token: Some("fake-refresh-value".to_owned()),
        expires_at: SystemTime::UNIX_EPOCH,
        scopes: vec![CHAT_SEND_SCOPE.to_owned()],
    };
    let printed = format!("{:?}", DevicePoll::Authorized(tokens));
    assert!(
        !printed.contains("fake-access-value") && !printed.contains("fake-refresh-value"),
        "no token in Debug: {printed}"
    );
    assert!(
        printed.contains(CHAT_SEND_SCOPE),
        "scopes still show: {printed}"
    );
    let flow = DeviceFlow {
        user_code: "ABCD-EFGH".to_owned(),
        verification_uri: "https://example.invalid/activate".to_owned(),
        expires_in: Duration::from_secs(1800),
        interval: Duration::from_secs(5),
        device_code: "fake-device-value".to_owned(),
    };
    let printed = format!("{flow:?}");
    assert!(
        !printed.contains("fake-device-value"),
        "no device code in Debug: {printed}"
    );
    assert!(
        printed.contains("ABCD-EFGH"),
        "the user code shows: {printed}"
    );
}
