//! Live Twitch playback routes for step twitch-live-playback: the
//! `/x/streams/twitch/{login}` info endpoint, the rewritten HLS playlists
//! under `/x/hls/twitch/`, and the media proxy contract. Every handler
//! here is ours (never Piped-compatible), and only the two Twitch CDN
//! suffixes over https are ever fetched.

mod common;

use std::collections::VecDeque;
use std::sync::Arc;

use axum::Router;
use axum::http::StatusCode;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use common::StubExtractor;
use relay::{DeArrowClient, RelayConfig, RydClient, SponsorBlockClient};
use serde_json::{Value, json};

use api::{AccountsSettings, ApiState, ChannelFeedCache};

/// A minimal GQL/HLS stub: a queue of canned responses, each a status and
/// a body. GQL requests (path `/graphql`) and playlist fetches (path
/// `/usher/...`) draw from the same queue, in arrival order; an empty
/// queue answers 429. Responses the test gave no content type for are
/// served as JSON.
struct StubTwitch {
    endpoint: String,
    handle: tokio::task::JoinHandle<()>,
}

impl StubTwitch {
    async fn start(bodies: Vec<(u16, String, String)>) -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("the stub binds an ephemeral port");
        let endpoint = format!("http://{}", listener.local_addr().expect("stub addr"));
        let queue = Arc::new(std::sync::Mutex::new(VecDeque::from(bodies)));
        let handle = tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let queue = queue.clone();
                tokio::spawn(async move {
                    read_request(&mut socket).await;
                    let reply = {
                        let mut queue = queue.lock().expect("stub queue");
                        match queue.pop_front() {
                            Some((status, content_type, body)) => format!(
                                "HTTP/1.1 {status} OK\r\ncontent-type: {content_type}\r\n\
                                 content-length: {}\r\nconnection: close\r\n\r\n{body}",
                                body.len()
                            ),
                            None => "HTTP/1.1 429 Too Many Requests\r\ncontent-length: 0\r\n\
                                      connection: close\r\n\r\n"
                                .to_string(),
                        }
                    };
                    let _ = socket.write_all(reply.as_bytes()).await;
                    let _ = socket.shutdown().await;
                });
            }
        });
        Self { endpoint, handle }
    }

    fn gql_url(&self) -> String {
        format!("{}/graphql", self.endpoint)
    }

    fn usher_url(&self) -> String {
        format!("{}/usher/", self.endpoint)
    }

    fn shutdown(&self) {
        self.handle.abort();
    }
}

/// Reads a request until its headers (and body, per content-length) are
/// consumed, so the client sees a complete write before the stub replies.
async fn read_request(socket: &mut tokio::net::TcpStream) {
    let mut request = Vec::new();
    let mut buf = [0_u8; 1024];
    loop {
        let read = socket.read(&mut buf).await.unwrap_or(0);
        if read == 0 {
            break;
        }
        request.extend_from_slice(&buf[..read]);
        let headers_end = match request.windows(4).position(|w| w == b"\r\n\r\n") {
            Some(at) => at + 4,
            None => continue,
        };
        let text = String::from_utf8_lossy(&request[..headers_end]);
        let declared = text
            .lines()
            .find_map(|line| {
                let lower = line.to_ascii_lowercase();
                let rest = lower.strip_prefix("content-length:")?;
                rest.trim().parse::<usize>().ok()
            })
            .unwrap_or(0);
        if request.len() >= headers_end + declared {
            break;
        }
    }
}

/// The canned GQL `PlaybackAccessToken` answer of one live channel: the
/// access token and the user with its live stream, as the web query shapes
/// them.
fn gql_live(login: &str) -> String {
    json!({
        "data": {
            "streamPlaybackAccessToken": {
                "value": "{\"token\":\"abc\"}",
                "signature": "sig42"
            },
            "user": {
                "id": "1341209428",
                "displayName": login,
                "login": login.to_ascii_lowercase(),
                "stream": {
                    "id": "4242",
                    "title": "Stream title",
                    "createdAt": "2026-11-24T09:00:00Z",
                    "viewersCount": 1234,
                    "type": "live",
                    "game": { "displayName": "Stardew Valley" }
                }
            }
        },
        "errors": []
    })
    .to_string()
}

/// The canned GQL answer of an offline channel.
fn gql_offline(login: &str) -> String {
    json!({
        "data": {
            "streamPlaybackAccessToken": {
                "value": "{\"token\":\"abc\"}",
                "signature": "sig42"
            },
            "user": { "id": "1", "displayName": login, "login": login, "stream": null }
        },
        "errors": []
    })
    .to_string()
}

/// The canned GQL answer for an unknown channel.
fn gql_unknown() -> String {
    json!({ "data": { "streamPlaybackAccessToken": null, "user": null }, "errors": [] }).to_string()
}

/// An https host under `ttvnw.net`, like the real usher hosts: the only
/// kind of URL the rewriter may ever emit or fetch.
const CDN: &str = "https://video-weaver.test00.hls.ttvnw.net";

/// The canned usher master playlist: two video qualities and an audio
/// rendition, all on the stub's Twitch-shaped host, laid out like a real
/// usher answer (the audio-only stream variant listed last).
fn master_playlist(origin: &str) -> String {
    format!(
        "#EXTM3U\n\
         #EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"audio_0\",NAME=\"audio\",DEFAULT=YES,URI=\"{origin}/usher/audio/index.m3u8?sig=1&token=t&quality=audio_only\"\n\
         #EXT-X-STREAM-INF:BANDWIDTH=6000000,RESOLUTION=1920x1080,FRAME-RATE=60,CODECS=\"avc1.640028,mp4a.40.2\",AUDIO=\"audio_0\"\n\
         {origin}/usher/ch.m3u8?sig=1&token=t&quality=1080p60\n\
         #EXT-X-STREAM-INF:BANDWIDTH=4000000,RESOLUTION=1280x720,FRAME-RATE=60,CODECS=\"avc1.640028,mp4a.40.2\",AUDIO=\"audio_0\"\n\
         {origin}/usher/ch.m3u8?sig=1&token=t&quality=720p60\n\
         #EXT-X-STREAM-INF:BANDWIDTH=256000,RESOLUTION=0x0,CODECS=\"mp4a.40.2\",AUDIO=\"audio_0\"\n\
         {origin}/usher/ch.m3u8?sig=1&token=t&quality=audio_only\n"
    )
}

/// A router like the follow-import tests' `app_with_twitch`, but the Twitch
/// source is pointed at the stub for both GQL and the usher fetches.
fn app_with_twitch(stub_gql: &str, stub_usher: &str) -> Router {
    let relay_config = RelayConfig::default();
    let state = ApiState {
        extractor: Arc::new(StubExtractor),
        public_url_proxy_base: "https://proxy.example/proxy".to_string(),
        public_url: "https://example.com".to_string(),
        hash_secret: None,
        sponsorblock: Arc::new(SponsorBlockClient::new(relay_config.clone())),
        dearrow: Arc::new(DeArrowClient::new(relay_config.clone())),
        ryd: Arc::new(RydClient::new(relay_config.clone())),
        max_dearrow_ids: relay_config.max_dearrow_ids,
        limits: api::InboundLimits::new(api::LimitsConfig::default()),
        login_limiter: Arc::new(api::LoginLimiter::default()),
        db: None,
        accounts: AccountsSettings {
            registration_enabled: false,
            session_ttl_secs: 86_400,
        },
        feed_cache: ChannelFeedCache::new(),
        twitch: Arc::new(
            api::TwitchSource::new(
                reqwest::Client::new(),
                url::Url::parse(stub_gql).expect("a valid stub url"),
            )
            .with_usher_base(url::Url::parse(stub_usher).expect("a valid usher url")),
        ),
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
    };
    api::router(state)
}

async fn get_status(app: Router, path: &str) -> (StatusCode, String, String) {
    use axum::body::to_bytes;
    use axum::http::Request;
    use tower::ServiceExt;
    let response = app
        .oneshot(
            Request::builder()
                .uri(path)
                .body(axum::body::Body::empty())
                .expect("a valid request"),
        )
        .await
        .expect("the router responds");
    let content_type = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
        .to_string();
    let status = response.status();
    let body = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("the body collects");
    (
        status,
        String::from_utf8_lossy(&body).into_owned(),
        content_type,
    )
}

#[tokio::test]
async fn x_streams_twitch_live_returns_playlist_and_variants() {
    let stub2 = StubTwitch::start(vec![
        (200, "application/json".into(), gql_live("CoolChan")),
        (
            200,
            "application/vnd.apple.mpegurl".into(),
            master_playlist(CDN),
        ),
    ])
    .await;
    let app = app_with_twitch(&stub2.gql_url(), &stub2.usher_url());
    let (status, body, _) = get_status(app, "/x/streams/twitch/coolchan").await;
    assert_eq!(status, StatusCode::OK, "the live info: {body}");
    let info: Value = serde_json::from_str(&body).expect("JSON info");
    assert_eq!(info["service"], "twitch");
    assert_eq!(info["id"], "1341209428");
    assert_eq!(info["login"], "coolchan");
    assert_eq!(info["title"], "Stream title");
    assert_eq!(info["game"], "Stardew Valley");
    assert_eq!(info["viewers"], 1234);
    assert_eq!(info["startedMs"], 1_795_510_800_000_i64);
    assert_eq!(
        info["playlistUrl"], "https://example.com/x/hls/twitch/coolchan.m3u8",
        "the playlist URL is our own endpoint"
    );
    let variants = info["variants"].as_array().expect("a variant list");
    assert_eq!(variants.len(), 3, "two qualities and the audio stream");
    assert_eq!(variants[0]["label"], "1080p60");
    assert_eq!(variants[0]["height"], 1080);
    assert_eq!(variants[0]["frameRate"], 60.0);
    assert_eq!(variants[1]["label"], "720p60");
    assert_eq!(variants[2]["label"], "audio_only");
    assert_eq!(variants[2]["audioOnly"], true);
    assert!(
        !body.contains("ttnw.com") && !body.contains(&stub2.endpoint),
        "the JSON never leaks upstream URLs: {body}"
    );
    stub2.shutdown();
}

#[tokio::test]
async fn x_streams_twitch_offline_is_503_unknown_is_404() {
    let stub = StubTwitch::start(vec![
        (200, "application/json".into(), gql_offline("coolchan")),
        (200, "application/json".into(), gql_unknown()),
    ])
    .await;
    let app = app_with_twitch(&stub.gql_url(), &stub.usher_url());
    let (status, body, _) = get_status(app.clone(), "/x/streams/twitch/coolchan").await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "offline: {body}");
    assert!(body.contains("channel is offline"), "the reason: {body}");
    let (status, body, _) = get_status(app, "/x/streams/twitch/nobody").await;
    assert_eq!(status, StatusCode::NOT_FOUND, "unknown: {body}");
    stub.shutdown();
}

#[tokio::test]
async fn x_streams_twitch_rejects_bad_logins_without_a_request() {
    let stub = StubTwitch::start(vec![]).await;
    let app = app_with_twitch(&stub.gql_url(), &stub.usher_url());
    for path in [
        "/x/streams/twitch/not%20a%20login",
        "/x/streams/twitch/way%20too%20long%20channel%20login%20name",
        "/x/streams/twitch/oops-dash",
    ] {
        let (status, body, _) = get_status(app.clone(), path).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{path}: {body}");
    }
    stub.shutdown();
}

#[tokio::test]
async fn master_endpoint_rewrites_variants_to_our_endpoints() {
    let stub = StubTwitch::start(vec![
        (200, "application/json".into(), gql_live("coolchan")),
        (
            200,
            "application/vnd.apple.mpegurl".into(),
            master_playlist(CDN),
        ),
    ])
    .await;
    let app = app_with_twitch(&stub.gql_url(), &stub.usher_url());
    let (status, body, content_type) = get_status(app, "/x/hls/twitch/coolchan.m3u8").await;
    assert_eq!(status, StatusCode::OK, "the master: {body}");
    assert!(
        content_type.contains("mpegurl"),
        "HLS content type: {content_type}"
    );
    assert!(body.contains("#EXTM3U"), "a playlist: {body}");
    assert!(
        body.contains("/x/hls/twitch/coolchan/1080p60.m3u8?u="),
        "our variant paths, carrying their upstream: {body}"
    );
    assert!(
        body.contains("/x/hls/twitch/coolchan/audio_only.m3u8?u="),
        "the audio rendition: {body}"
    );
    assert!(
        !body.contains("ttvnw.net/usher"),
        "no upstream URL in the clear: {body}"
    );
    stub.shutdown();
}

#[tokio::test]
async fn variant_endpoint_refuses_urls_off_the_twitch_https_suffixes() {
    // The success path (fetch + media rewrite) is unit-tested in the api
    // crate; over the route only rejections are reachable without real
    // Twitch traffic, since `u` must be an https URL under the two Twitch
    // suffixes and no test can stand in for those hosts.
    let stub = StubTwitch::start(vec![]).await;
    let app = app_with_twitch(&stub.gql_url(), &stub.usher_url());
    let encode = |url: &str| {
        format!(
            "/x/hls/twitch/coolchan/720p60.m3u8?u={}",
            url::form_urlencoded::byte_serialize(url.as_bytes()).collect::<String>()
        )
    };
    let (status, body, _) = get_status(app.clone(), &encode("https://evil.example/x.m3u8")).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "foreign host: {body}");
    let (status, body, _) = get_status(app.clone(), &encode("https://evil-ttvnw.net/x.m3u8")).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "lookalike: {body}");
    let (status, body, _) = get_status(
        app.clone(),
        &encode("http://video-weaver.test00.hls.ttvnw.net/x.m3u8"),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "plain http: {body}");
    let (status, body, _) = get_status(app, "/x/hls/twitch/coolchan/720p60.m3u8").await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "no u at all: {body}");
    stub.shutdown();
}

#[tokio::test]
#[ignore = "requires test database"]
async fn twitch_stays_out_of_the_piped_endpoints() {
    // A Twitch follow must not make /api/v1/feeds/subscriptions answer any
    // twitch item; the twitch id is only ever a string inside the feed's
    // YouTube answer. This needs no Twitch traffic at all: the endpoints
    // answer from the (here empty) database and the stub extractor.
    let test_db = db::TestDb::new().await;
    let relay_config = RelayConfig::default();
    let state = ApiState {
        extractor: Arc::new(StubExtractor),
        public_url_proxy_base: "https://proxy.example/proxy".to_string(),
        public_url: "https://example.com".to_string(),
        hash_secret: None,
        sponsorblock: Arc::new(SponsorBlockClient::new(relay_config.clone())),
        dearrow: Arc::new(DeArrowClient::new(relay_config.clone())),
        ryd: Arc::new(RydClient::new(relay_config.clone())),
        max_dearrow_ids: relay_config.max_dearrow_ids,
        limits: api::InboundLimits::new(api::LimitsConfig::default()),
        login_limiter: Arc::new(api::LoginLimiter::default()),
        db: Some(test_db.db().clone()),
        accounts: AccountsSettings {
            registration_enabled: true,
            session_ttl_secs: 86_400,
        },
        feed_cache: ChannelFeedCache::new(),
        twitch: Arc::new(api::TwitchSource::new(
            reqwest::Client::new(),
            url::Url::parse("http://127.0.0.1:1/graphql").expect("a valid url"),
        )),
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
    };
    let app = api::router(state);
    let (status, body, _type) =
        common::accounts::get_text(app.clone(), "/api/v1/feeds/subscriptions", None).await;
    assert!(
        matches!(
            status,
            StatusCode::OK | StatusCode::UNAUTHORIZED | StatusCode::NOT_FOUND
        ),
        "the feed answers: {status} {body}"
    );
    assert!(
        !body.contains("twitch"),
        "the Piped feed never mentions twitch: {body}"
    );
    let (status, body, _) = get_status(app.clone(), "/x/streams/twitch/cool%20chan").await;
    assert_eq!(status, StatusCode::NOT_FOUND, "bad login: {body}");
    test_db.drop_schema().await;
}
