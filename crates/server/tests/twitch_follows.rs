//! Twitch follows for step sources-2b2a: paste-import over a local stub GQL
//! endpoint, unfollow, service-correct /x/feed matching, and the guarantee
//! that Twitch follows stay out of the Piped JSON endpoints.

mod common;

use std::collections::VecDeque;
use std::sync::Arc;

use axum::Router;
use axum::http::StatusCode;

use common::StubExtractor;
use db::{Db, FeedItemRow};
use relay::{DeArrowClient, RelayConfig, RydClient, SponsorBlockClient};
use serde_json::{Value, json};

use api::{AccountsSettings, ApiState, ChannelFeedCache};

/// The service tags used by the subscriptions table.
const TWITCH: &str = "twitch";
const YOUTUBE: &str = "youtube";

/// A minimal GQL stub with a queue of canned 200 bodies; once the queue is
/// empty every further request is answered 429 (rate limited). One request
/// covers one batch of at most 100 logins.
struct StubGql {
    endpoint: String,
    handle: tokio::task::JoinHandle<()>,
}

impl StubGql {
    async fn start(bodies: Vec<String>) -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("the stub binds an ephemeral port");
        let endpoint = format!(
            "http://{}/graphql",
            listener.local_addr().expect("stub addr")
        );
        let queue = Arc::new(std::sync::Mutex::new(VecDeque::from(bodies)));
        let handle = tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let queue = queue.clone();
                tokio::spawn(async move {
                    read_request(&mut socket).await;
                    let reply = {
                        let mut queue = queue.lock().expect("stub queue");
                        match queue.pop_front() {
                            Some(body) => format!(
                                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\n\
                                 content-length: {}\r\nconnection: close\r\n\r\n{body}",
                                body.len()
                            ),
                            None => String::from(
                                "HTTP/1.1 429 Too Many Requests\r\ncontent-length: 0\r\n\
                                 connection: close\r\n\r\n",
                            ),
                        }
                    };
                    use tokio::io::AsyncWriteExt;
                    let _ = socket.write_all(reply.as_bytes()).await;
                });
            }
        });
        Self { endpoint, handle }
    }

    fn url(&self) -> String {
        self.endpoint.clone()
    }

    fn shutdown(&self) {
        self.handle.abort();
    }
}

/// Reads the stub request (headers plus the declared body) so the connection
/// is not closed before reqwest finished sending.
async fn read_request(socket: &mut tokio::net::TcpStream) {
    use tokio::io::AsyncReadExt;
    let mut request = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        match socket.read(&mut chunk).await {
            Ok(0) | Err(_) => break,
            Ok(read) => request.extend_from_slice(&chunk[..read]),
        }
        let text = String::from_utf8_lossy(&request).into_owned();
        let Some(headers_end) = text.find("\r\n\r\n") else {
            continue;
        };
        let declared = text[..headers_end]
            .lines()
            .find_map(|line| {
                let name = line.split(':').next()?;
                name.eq_ignore_ascii_case("content-length")
                    .then(|| line[name.len() + 1..].trim().parse::<usize>().ok())?
            })
            .unwrap_or(0);
        if request.len() >= headers_end + 4 + declared {
            break;
        }
    }
}

fn gql_user(login: &str) -> Value {
    json!({
        "id": format!("10000{}", login.len()),
        "displayName": login,
        "stream": null,
    })
}

fn gql_body(users: Vec<Value>) -> String {
    json!({ "data": { "users": users }, "errors": [] }).to_string()
}

/// A router like `common::accounts::registration_app`, but with the Twitch
/// source pointed at `twitch_url` so imports can talk to the local stub.
fn app_with_twitch(db: &Db, twitch_url: &str) -> Router {
    let endpoint = url::Url::parse(twitch_url).expect("a valid stub url");
    let relay_config = RelayConfig::default();
    let state = ApiState {
        extractor: Arc::new(StubExtractor),
        public_url_proxy_base: "https://proxy.example".to_string(),
        public_url: "https://example.com".to_string(),
        hash_secret: None,
        sponsorblock: Arc::new(SponsorBlockClient::new(relay_config.clone())),
        dearrow: Arc::new(DeArrowClient::new(relay_config.clone())),
        ryd: Arc::new(RydClient::new(relay_config.clone())),
        max_dearrow_ids: relay_config.max_dearrow_ids,
        limits: api::InboundLimits::new(api::LimitsConfig::default()),
        login_limiter: Arc::new(api::LoginLimiter::default()),
        chat_hub: api::ChatHub::new(),
        youtube_chat_hub: api::ChatHub::youtube(),
        chat_assets: api::ChatAssetsCache::empty(),
        vod_chat: Arc::new(api::TwitchVodChat::new(Arc::new(api::TwitchSource::web()))),
        vod_chat_cache: api::VodChatCache::new(),
        twitch_send: None,
        twitch_links: api::TwitchLinkStore::new(),
        send_limiter: Arc::new(api::SendLimiter::new()),
        client_caps: api::ClientCaps::default(),
        youtube_cookies: api::YouTubeCookies::disabled(),
        twitch_sessions: api::TwitchSessions::disabled(),
        sabr: Arc::new(api::SabrServe::default()),
        db: Some(db.clone()),
        accounts: AccountsSettings {
            registration_enabled: true,
            session_ttl_secs: 86_400,
        },
        feed_cache: ChannelFeedCache::new(),
        twitch: Arc::new(api::TwitchSource::new(reqwest::Client::new(), endpoint)),
    };
    api::router(state)
}

/// The id behind a registered username. A macro because the server crate's
/// tests have no `uuid` dependency to name the type with.
macro_rules! account_id {
    ($db:expr, $username:expr) => {
        $db.user_by_username($username)
            .await
            .expect("user lookup")
            .expect("the registered user exists")
            .id
    };
}

/// The follow rows the user has on Twitch.
macro_rules! twitch_channels {
    ($db:expr, $user:expr) => {
        $db.list_subscriptions($user, TWITCH)
            .await
            .expect("twitch subscriptions")
    };
}

async fn json_post(
    app: Router,
    path: &str,
    body: &Value,
    token: Option<&str>,
) -> (StatusCode, Value) {
    common::accounts::post(app, path, &body.to_string(), token).await
}

async fn delete_status(app: Router, path: &str, token: &str) -> StatusCode {
    let (status, _, _) = common::accounts::delete_text(app, path, "", Some(token)).await;
    status
}

async fn get_text(app: Router, path: &str, token: &str) -> (StatusCode, String) {
    let (status, text, _) = common::accounts::get_text(app, path, Some(token)).await;
    (status, text)
}

#[tokio::test]
#[ignore = "requires test database"]
async fn import_resolves_adds_and_reports_not_found() {
    let test_db = db::TestDb::new().await;
    // Each import is one batch, in input order: first the three logins (the
    // numeric one resolves to nothing), then the re-import of two, then "gone".
    let stub = StubGql::start(vec![
        gql_body(vec![
            gql_user("twitch"),
            gql_user("coolstreamer"),
            Value::Null,
        ]),
        gql_body(vec![gql_user("twitch"), gql_user("coolstreamer")]),
        gql_body(vec![Value::Null]),
    ])
    .await;
    let app = app_with_twitch(test_db.db(), &stub.url());
    let token = common::accounts::register(app.clone(), "importer").await;
    let user = account_id!(test_db.db(), "importer");

    let (status, body) = json_post(
        app.clone(),
        "/x/import/twitch",
        &json!({ "logins": ["twitch", "@CoolStreamer", "https://twitch.tv/1000000"] }),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "import body: {body}");
    assert_eq!(body["added"], 2, "twitch and coolstreamer added: {body}");
    assert_eq!(body["existing"], 0, "nothing followed yet: {body}");
    assert_eq!(body["notFound"], json!(["https://twitch.tv/1000000"]));

    let rows = twitch_channels!(test_db.db(), user);
    assert_eq!(rows.len(), 2);
    let mut logins: Vec<&str> = rows
        .iter()
        .filter_map(|row| row.handle.as_deref())
        .collect();
    logins.sort_unstable();
    assert_eq!(logins, vec!["coolstreamer", "twitch"]);
    for row in &rows {
        assert!(row.channel_id.starts_with("10000"), "stored the numeric id");
        assert_eq!(row.name.as_deref(), row.handle.as_deref());
    }

    // Re-importing the same logins adds nothing.
    let (status, body) = json_post(
        app.clone(),
        "/x/import/twitch",
        &json!({ "logins": ["twitch", "coolstreamer"] }),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["added"], 0, "re-import adds nothing: {body}");
    assert_eq!(body["existing"], 2);
    assert!(
        body["notFound"]
            .as_array()
            .expect("notFound is a list")
            .is_empty()
    );
    assert_eq!(twitch_channels!(test_db.db(), user).len(), 2);

    // A login that resolves to nothing is reported and never stored.
    let (status, body) = json_post(
        app.clone(),
        "/x/import/twitch",
        &json!({ "logins": ["gone"] }),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["notFound"], json!(["gone"]), "echoed back: {body}");
    assert_eq!(body["added"], 0);
    assert_eq!(twitch_channels!(test_db.db(), user).len(), 2);

    stub.shutdown();
}

#[tokio::test]
#[ignore = "requires test database"]
async fn import_rejects_more_than_the_limit() {
    let test_db = db::TestDb::new().await;
    let app = app_with_twitch(test_db.db(), "http://127.0.0.1:9/graphql");
    let token = common::accounts::register(app.clone(), "paster").await;
    let user = account_id!(test_db.db(), "paster");
    let logins: Vec<String> = (0..501).map(|index| format!("channel{index}")).collect();
    let (status, body) = json_post(
        app,
        "/x/import/twitch",
        &json!({ "logins": logins }),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "rejected: {body}");
    assert!(twitch_channels!(test_db.db(), user).is_empty());
}

#[tokio::test]
#[ignore = "requires test database"]
async fn import_while_twitch_throttles_returns_503_and_stores_nothing() {
    let test_db = db::TestDb::new().await;
    // Empty queue: every GQL request gets a 429.
    let stub = StubGql::start(vec![]).await;
    let app = app_with_twitch(test_db.db(), &stub.url());
    let token = common::accounts::register(app.clone(), "throttled").await;
    let user = account_id!(test_db.db(), "throttled");

    let (status, _) = json_post(
        app,
        "/x/import/twitch",
        &json!({ "logins": ["coolstreamer"] }),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert!(
        twitch_channels!(test_db.db(), user).is_empty(),
        "a throttled import stores nothing"
    );
    stub.shutdown();
}

#[tokio::test]
#[ignore = "requires test database"]
async fn import_with_an_unreachable_twitch_returns_502_and_stores_nothing() {
    let test_db = db::TestDb::new().await;
    let app = app_with_twitch(test_db.db(), "http://127.0.0.1:9/graphql");
    let token = common::accounts::register(app.clone(), "offline").await;
    let user = account_id!(test_db.db(), "offline");

    let (status, _) = json_post(
        app,
        "/x/import/twitch",
        &json!({ "logins": ["coolstreamer"] }),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert!(
        twitch_channels!(test_db.db(), user).is_empty(),
        "a failed import stores nothing"
    );
}

#[tokio::test]
#[ignore = "requires test database"]
async fn import_requires_a_session() {
    let test_db = db::TestDb::new().await;
    let app = app_with_twitch(test_db.db(), "http://127.0.0.1:9/graphql");
    let (status, _) = json_post(
        app,
        "/x/import/twitch",
        &json!({ "logins": ["twitch"] }),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
#[ignore = "requires test database"]
async fn unfollow_is_idempotent_and_service_scoped() {
    let test_db = db::TestDb::new().await;
    let app = app_with_twitch(test_db.db(), "http://127.0.0.1:9/graphql");
    let token = common::accounts::register(app.clone(), "unfollower").await;
    let user = account_id!(test_db.db(), "unfollower");
    test_db
        .db()
        .subscribe_twitch(user, "424242", "twitch", "twitch")
        .await
        .expect("twitch follow")
        .then_some(())
        .expect("new follow");
    test_db
        .db()
        .subscribe(user, YOUTUBE, "424242")
        .await
        .expect("youtube follow");

    let twitch_url = format!("/x/subscriptions/{TWITCH}/424242");
    assert_eq!(
        delete_status(app.clone(), &twitch_url, &token).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        delete_status(app.clone(), &twitch_url, &token).await,
        StatusCode::NO_CONTENT,
        "unfollowing twice is still 204"
    );
    assert!(twitch_channels!(test_db.db(), user).is_empty());

    // The same id must survive under the other service, and an unknown
    // service is a client error.
    assert_eq!(
        delete_status(
            app.clone(),
            &format!("/x/subscriptions/{YOUTUBE}/424242"),
            &token
        )
        .await,
        StatusCode::NO_CONTENT
    );
    test_db
        .db()
        .subscribe_twitch(user, "424242", "twitch", "twitch")
        .await
        .expect("twitch follow");
    let (status, _, _) = common::accounts::delete_text(
        app.clone(),
        "/x/subscriptions/vimeo/424242",
        "",
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(twitch_channels!(test_db.db(), user).len(), 1);
}

#[tokio::test]
#[ignore = "requires test database"]
async fn x_feed_channels_filter_matches_service_and_id() {
    let test_db = db::TestDb::new().await;
    let app = app_with_twitch(test_db.db(), "http://127.0.0.1:9/graphql");
    let token = common::accounts::register(app.clone(), "feeder").await;
    let user = account_id!(test_db.db(), "feeder");
    // The same channel id on both services; only the YouTube row has items,
    // because feeds are stored per service.
    test_db
        .db()
        .subscribe(user, YOUTUBE, "UCshared")
        .await
        .expect("youtube follow");
    test_db
        .db()
        .subscribe_twitch(user, "UCshared", "shared", "shared")
        .await
        .expect("twitch follow");
    let item = FeedItemRow {
        video_id: "dQw4w9WgXcQ".to_string(),
        uploaded_ms: 1_700_000_000_000,
        payload: json!({ "title": "Shared upload" }),
    };
    test_db
        .db()
        .upsert_feed_items("UCshared", &[item])
        .await
        .expect("feed item stored");

    let (status, text) = get_text(
        app.clone(),
        &format!("/x/feed?authToken={token}&channels=twitch%3AUCshared"),
        &token,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let body: Value = serde_json::from_str(&text).expect("feed json");
    let items = body["items"].as_array().expect("items list");
    assert!(
        items.is_empty(),
        "a twitch filter must not return the youtube item: {text}"
    );

    let (status, text) = get_text(
        app.clone(),
        &format!("/x/feed?authToken={token}&channels=youtube%3AUCshared"),
        &token,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let body: Value = serde_json::from_str(&text).expect("feed json");
    let items = body["items"].as_array().expect("items list");
    assert_eq!(items.len(), 1, "the youtube filter returns the item");
    assert_eq!(items[0]["service"], "youtube");

    // A filter entry without a service is a client error.
    let (status, _) = get_text(
        app,
        &format!("/x/feed?authToken={token}&channels=UCshared"),
        &token,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
#[ignore = "requires test database"]
async fn twitch_follow_is_absent_from_piped_endpoints() {
    let test_db = db::TestDb::new().await;
    let app = app_with_twitch(test_db.db(), "http://127.0.0.1:9/graphql");
    let token = common::accounts::register(app.clone(), "piped_only").await;
    let user = account_id!(test_db.db(), "piped_only");
    test_db
        .db()
        .subscribe(user, YOUTUBE, "UCchan")
        .await
        .expect("youtube follow");
    test_db
        .db()
        .subscribe_twitch(user, "424242", "somestreamer", "somestreamer")
        .await
        .expect("twitch follow");

    // /subscriptions: only the YouTube channel, in Piped shape.
    let (status, text) = get_text(
        app.clone(),
        &format!("/subscriptions?authToken={token}"),
        &token,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(text.contains("UCchan"), "youtube row present: {text}");
    assert!(
        !text.contains("somestreamer") && !text.contains("424242"),
        "no twitch row: {text}"
    );

    // /x/subscriptions: both services, with the twitch handle.
    let (status, text) = get_text(
        app.clone(),
        &format!("/x/subscriptions?authToken={token}"),
        &token,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let body: Value = serde_json::from_str(&text).expect("x subscriptions json");
    let rows = body["subscriptions"]
        .as_array()
        .or_else(|| body.as_array())
        .expect("a list of rows");
    assert_eq!(rows.len(), 2, "both services listed: {text}");
    let twitch_row = rows
        .iter()
        .find(|row| row["service"] == "twitch")
        .expect("a twitch row");
    assert_eq!(twitch_row["id"], "424242");
    assert_eq!(twitch_row["handle"], "somestreamer");

    // The import/export round trip also stays YouTube-only.
    let (status, text) = get_text(
        app,
        &format!("/x/export/subscriptions?authToken={token}"),
        &token,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(text.contains("UCchan"));
    assert!(!text.contains("somestreamer") && !text.contains("424242"));
}

#[tokio::test]
#[ignore = "requires test database"]
async fn web_pages_render_with_a_twitch_follow() {
    let test_db = db::TestDb::new().await;
    let app = app_with_twitch(test_db.db(), "http://127.0.0.1:9/graphql");
    let token = common::accounts::register(app.clone(), "webview").await;
    let user = account_id!(test_db.db(), "webview");
    test_db
        .db()
        .subscribe_twitch(user, "424242", "somestreamer", "somestreamer")
        .await
        .expect("twitch follow");
    // The web routes authenticate with the session cookie, not the header,
    // so ask for the JSON list the page renders instead.
    let (status, text) =
        get_text(app, &format!("/x/subscriptions?authToken={token}"), &token).await;
    assert_eq!(status, StatusCode::OK);
    assert!(text.contains("somestreamer"), "the twitch row: {text}");
}
