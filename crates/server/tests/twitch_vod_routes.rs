//! Route tests for the Twitch VOD routes (step twitch-vod-1b): the info
//! JSON, the rewritten VOD playlists, the VOD list, their error mapping, and
//! that the `twitchVods` capability is advertised. The Twitch source is
//! pointed at a local GQL/usher stub; the one ignored `net_` test goes to
//! real Twitch through our own rewrite.

mod common;

use std::collections::VecDeque;
use std::sync::Arc;

use axum::Router;
use axum::body::to_bytes;
use axum::http::{Request, StatusCode};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tower::ServiceExt;

use common::StubExtractor;
use relay::{DeArrowClient, RelayConfig, RydClient, SponsorBlockClient};
use serde_json::{Value, json};

use api::{AccountsSettings, ApiState, ChannelFeedCache, TwitchSource};

/// The VOD-retention assumption the routes promise (60 days, in ms).
const RETENTION_MS: i64 = 60 * 24 * 60 * 60 * 1000;

/// A minimal GQL/usher stub: a queue of canned responses drawn in arrival
/// order; an empty queue answers 429.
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

    fn shutdown(&self) {
        self.handle.abort();
    }
}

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

fn json_body(status: u16, body: &Value) -> (u16, String, String) {
    (status, "application/json".to_string(), body.to_string())
}

/// The GQL `VodData` answer for VOD 100, published 2026-11-14 (its ms
/// epoch is what the routes must report as `createdAt`).
fn vod_meta_body() -> (u16, String, String) {
    json_body(
        200,
        &json!({ "data": { "video": {
            "id": "100",
            "title": "Stream 100",
            "publishedAt": "2026-11-14T10:03:52Z",
            "lengthSeconds": 52775,
            "viewCount": 6166564,
            "previewThumbnailURL": "https://thumb.example/{w}x{h}",
            "game": { "displayName": "League of Legends" },
            "owner": { "login": "caedrel" }
        } } }),
    )
}

/// The GQL `PlaybackAccessToken` answer (VOD form).
fn vod_token_body() -> (u16, String, String) {
    json_body(
        200,
        &json!({ "data": { "videoPlaybackAccessToken": {
            "value": "{\"channel\":\"caedrel\"}", "signature": "abc123"
        } } }),
    )
}

/// The usher VOD master: two variants on a rotating CloudFront host.
fn vod_master_body() -> (u16, String, String) {
    (
        200,
        "application/vnd.apple.mpegurl".to_string(),
        "#EXTM3U\n\
         #EXT-X-STREAM-INF:BANDWIDTH=6000000,RESOLUTION=1920x1080\n\
         https://d3EXAMPLE.cloudfront.net/v/100/x/index-video-only.m3u8?sig=1&token=t&quality=1080p\n\
         #EXT-X-STREAM-INF:BANDWIDTH=256000\n\
         https://d3EXAMPLE.cloudfront.net/v/100/x/index-audio-only.m3u8?sig=1&token=t&quality=audio_only\n"
            .to_string(),
    )
}

/// The two stub answers the master route consumes: the playback token and
/// the usher master (the metadata is the info route's).
fn master_queue() -> Vec<(u16, String, String)> {
    vec![vod_token_body(), vod_master_body()]
}

/// A VOD list GQL answer with `count` nodes.
fn list_body(count: usize) -> (u16, String, String) {
    let edges: Vec<Value> = (0..count)
        .map(|i| {
            json!({ "node": {
                "id": (100 + i).to_string(),
                "title": format!("Stream {i}"),
                "publishedAt": "2026-11-14T10:03:52Z",
                "lengthSeconds": 52775,
                "viewCount": 6166564,
                "previewThumbnailURL": "https://thumb.example/{w}x{h}",
                "game": { "displayName": "League of Legends" },
                "owner": { "login": "caedrel" }
            } })
        })
        .collect();
    json_body(
        200,
        &json!({ "data": { "user": { "id": "9", "videos": { "edges": edges } } } }),
    )
}

/// A router whose Twitch source answers from the stub.
fn app_with_stub(stub: &StubTwitch) -> Router {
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
        db: None,
        accounts: AccountsSettings {
            registration_enabled: false,
            session_ttl_secs: 86_400,
        },
        feed_cache: ChannelFeedCache::new(),
        twitch: Arc::new(
            TwitchSource::new(
                reqwest::Client::new(),
                url::Url::parse(&format!("{}/graphql", stub.endpoint)).expect("a valid stub url"),
            )
            .with_usher_base(
                url::Url::parse(&format!("{}/usher/", stub.endpoint)).expect("a valid usher url"),
            ),
        ),
    };
    api::router(state)
}

async fn get(app: Router, path: &str) -> (StatusCode, Value, String, Vec<u8>) {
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
    let cache_control = response
        .headers()
        .get("cache-control")
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
        .to_string();
    let status = response.status();
    let body = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("the body collects");
    let json = serde_json::from_slice(&body).unwrap_or(Value::Null);
    (
        status,
        json,
        format!("{content_type};{cache_control}"),
        body.to_vec(),
    )
}

#[tokio::test]
async fn vod_info_json_carries_shape_and_expiry() {
    // Only the metadata answer is queued: a token or master request would
    // draw the empty queue's 429 and fail the route.
    let stub = StubTwitch::start(vec![vod_meta_body()]).await;
    let (status, json, _, _) = get(app_with_stub(&stub), "/x/streams/twitch/vod/100").await;
    stub.shutdown();
    assert_eq!(status, StatusCode::OK, "vod info: {json}");
    assert_eq!(json["service"], "twitch");
    assert_eq!(json["id"], "100");
    assert_eq!(json["title"], "Stream 100");
    assert_eq!(json["channel"], "caedrel");
    assert_eq!(json["lengthSeconds"], 52775);
    let created = json["createdAt"].as_i64().expect("createdAt is ms");
    let expires = json["expiresAt"].as_i64().expect("expiresAt is ms");
    assert_eq!(
        expires - created,
        RETENTION_MS,
        "expiry is publish + 60 days"
    );
    assert!(json["mutedSegments"].is_array(), "mutedSegments is a list");
    assert_eq!(
        json["hls"], "https://example.com/x/hls/twitch/vod/100.m3u8",
        "hls points at our master endpoint"
    );
}

#[tokio::test]
async fn vod_info_does_not_fetch_the_playback_token() {
    // A token answer saying the VOD is not playable (subscriber-only): the
    // info route never asks for it, so the metadata still answers.
    let refused = json_body(
        200,
        &json!({ "data": { "videoPlaybackAccessToken": null } }),
    );
    let stub = StubTwitch::start(vec![vod_meta_body(), refused.clone()]).await;
    let (status, json, _, _) = get(app_with_stub(&stub), "/x/streams/twitch/vod/100").await;
    stub.shutdown();
    assert_eq!(status, StatusCode::OK, "the info answers: {json}");
    assert_eq!(json["title"], "Stream 100", "from the metadata");

    let stub = StubTwitch::start(vec![refused]).await;
    let (status, _, _, _) = get(app_with_stub(&stub), "/x/hls/twitch/vod/100.m3u8").await;
    stub.shutdown();
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "the refusal shows when playback asks for the master"
    );
}

#[tokio::test]
async fn vod_info_unknown_is_404_and_throttled_is_503() {
    let stub = StubTwitch::start(vec![json_body(200, &json!({ "data": { "video": null } }))]).await;
    let (status, _, _, _) = get(app_with_stub(&stub), "/x/streams/twitch/vod/100").await;
    stub.shutdown();
    assert_eq!(status, StatusCode::NOT_FOUND, "a deleted vod is 404");

    let stub = StubTwitch::start(vec![]).await;
    let (status, body, _, _) = get(app_with_stub(&stub), "/x/streams/twitch/vod/100").await;
    stub.shutdown();
    // Like the live route, upstream throttling surfaces as a retryable 503
    // (`ApiError::throttled`).
    assert_eq!(
        status,
        StatusCode::SERVICE_UNAVAILABLE,
        "throttling gives 503: {body}"
    );
    assert_eq!(body["error"], "throttled", "the kind says why");
}

#[tokio::test]
async fn vod_info_rejects_non_numeric_ids_without_upstream() {
    // An empty stub would 429 anything it is asked; 404 proves no request.
    let stub = StubTwitch::start(vec![]).await;
    let (status, _, _, _) = get(app_with_stub(&stub), "/x/streams/twitch/vod/abc").await;
    stub.shutdown();
    assert_eq!(status, StatusCode::NOT_FOUND, "a non-digit id is 404");
}

#[tokio::test]
async fn vod_master_endpoint_rewrites_variants_and_uses_no_store() {
    let stub = StubTwitch::start(master_queue()).await;
    let (status, _, headers, body) = get(app_with_stub(&stub), "/x/hls/twitch/vod/100.m3u8").await;
    stub.shutdown();
    assert_eq!(
        status,
        StatusCode::OK,
        "vod master: {}",
        String::from_utf8_lossy(&body)
    );
    let text = String::from_utf8_lossy(&body);
    let (content_type, cache_control) = headers.split_once(';').expect("split headers");
    assert_eq!(content_type, "application/vnd.apple.mpegurl");
    assert_eq!(
        cache_control, "private, no-store",
        "both playlist levels no-store"
    );
    assert!(
        text.contains(
            "https://example.com/x/hls/twitch/vod/100/1080p.m3u8?u=https%3A%2F%2Fd3EXAMPLE"
        ),
        "the variant points at our endpoint, carrying its upstream: {text}"
    );
    assert!(
        text.contains("/vod/100/audio_only.m3u8?u="),
        "the audio variant is rewritten"
    );
    assert!(
        text.contains("#EXT-X-STREAM-INF:BANDWIDTH=6000000"),
        "tags are kept"
    );
}

#[tokio::test]
async fn vod_master_endpoint_refuses_foreign_variant_hosts() {
    let foreign_master = (
        200,
        "application/vnd.apple.mpegurl".to_string(),
        "#EXTM3U\nhttps://evil.example/v/x.m3u8?quality=bad\n".to_string(),
    );
    let stub = StubTwitch::start(vec![vod_token_body(), foreign_master]).await;
    let (status, _, _, _) = get(app_with_stub(&stub), "/x/hls/twitch/vod/100.m3u8").await;
    stub.shutdown();
    assert_eq!(
        status,
        StatusCode::BAD_GATEWAY,
        "a foreign variant host 502s the master"
    );
}

#[tokio::test]
async fn vod_variant_endpoint_refuses_urls_off_the_allowlist() {
    let stub = StubTwitch::start(vec![]).await;
    for (label, path) in [
        (
            "http scheme",
            "/x/hls/twitch/vod/100/x.m3u8?u=http%3A%2F%2Fd3EXAMPLE.cloudfront.net%2Fv%2Fx.m3u8",
        ),
        (
            "foreign host",
            "/x/hls/twitch/vod/100/x.m3u8?u=https%3A%2F%2Fevil.example%2Fv%2Fx.m3u8",
        ),
        (
            "not a playlist",
            "/x/hls/twitch/vod/100/x.m3u8?u=https%3A%2F%2Fd3EXAMPLE.cloudfront.net%2Fv%2Fx.ts",
        ),
        (
            "bad vod id",
            "/x/hls/twitch/vod/abc/x.m3u8?u=https%3A%2F%2Fd3EXAMPLE.cloudfront.net%2Fv%2Fx.m3u8",
        ),
    ] {
        let (status, _, _, _) = get(app_with_stub(&stub), path).await;
        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "{label} is refused: {path}"
        );
    }
    stub.shutdown();
}

#[tokio::test]
async fn vod_list_returns_items_and_next_cursor() {
    let stub = StubTwitch::start(vec![list_body(31)]).await;
    let (status, json, _, _) = get(app_with_stub(&stub), "/x/channels/twitch/caedrel/videos").await;
    stub.shutdown();
    assert_eq!(status, StatusCode::OK, "vod list: {json}");
    let items = json["items"].as_array().expect("items is a list");
    assert_eq!(items.len(), 30, "one page is 30 items");
    assert_eq!(json["nextCursor"], "o30", "the next page cursor is carried");
    let first = &items[0];
    assert_eq!(first["id"], "100");
    assert_eq!(first["title"], "Stream 0");
    assert_eq!(first["viewCount"], 6166564);
    assert_eq!(first["game"], "League of Legends");
    assert!(first["createdAt"].is_i64(), "createdAt is ms");
    assert_eq!(first["lengthSeconds"], 52775);
    assert_eq!(first["thumbnail"], "https://thumb.example/{w}x{h}");
}

#[tokio::test]
async fn vod_list_unknown_login_is_404() {
    let stub = StubTwitch::start(vec![json_body(200, &json!({ "data": { "user": null } }))]).await;
    let (status, _, _, _) = get(app_with_stub(&stub), "/x/channels/twitch/nosuchuser/videos").await;
    stub.shutdown();
    assert_eq!(status, StatusCode::NOT_FOUND, "an unknown login is 404");
}

#[tokio::test]
async fn twitch_vod_capability_is_advertised() {
    let app = server::app::app(
        &server::server_config::ServerConfig::default(),
        StubExtractor,
        RelayConfig::default(),
    );
    let (status, json, _, _) = get(app, "/config").await;
    assert_eq!(status, StatusCode::OK, "config: {json}");
    let extensions = json["extensions"]
        .as_array()
        .expect("extensions is a list")
        .iter()
        .map(|name| name.as_str().unwrap_or_default())
        .collect::<Vec<_>>();
    assert!(
        extensions.contains(&"twitchVods"),
        "twitchVods is advertised: {extensions:?}"
    );
    // And the Piped /config keys are untouched by the addition.
    assert!(
        json.get("imageProxyUrl").is_some(),
        "the Piped config keys remain: {json}"
    );
}

/// The routes against real Twitch, through our own rewrite: find a recent
/// VOD of a channel that keeps broadcasts, ask our info endpoint, then our
/// master playlist, and prove the served master only names our endpoints.
#[tokio::test]
#[ignore = "requires network access to Twitch"]
async fn net_twitch_vod_playback() {
    let source = TwitchSource::web();
    let page = source
        .list_vods("Caedrel", None)
        .await
        .expect("the vod list works");
    let id = page
        .items
        .first()
        .expect("Caedrel has saved broadcasts")
        .id
        .clone();

    let relay_config = RelayConfig::default();
    let state = {
        let relay_config = relay_config.clone();
        ApiState {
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
            db: None,
            accounts: AccountsSettings {
                registration_enabled: false,
                session_ttl_secs: 86_400,
            },
            feed_cache: ChannelFeedCache::new(),
            twitch: Arc::new(TwitchSource::web()),
        }
    };
    let app = api::router(state);
    let (status, json, _, _) = get(app.clone(), &format!("/x/streams/twitch/vod/{id}")).await;
    assert_eq!(status, StatusCode::OK, "real vod info: {json}");
    assert_eq!(json["channel"], "caedrel", "the channel matches");

    let (status, _, _, body) = get(app, &format!("/x/hls/twitch/vod/{id}.m3u8")).await;
    assert_eq!(status, StatusCode::OK, "real vod master");
    let text = String::from_utf8_lossy(&body);
    for line in text.lines() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        assert!(
            line.starts_with("https://example.com/x/hls/twitch/vod/"),
            "every served variant URL is ours, got: {line}"
        );
    }
}

/// Media-server integration (12-11): list items carry the thumbnail at
/// three proxied sizes (from Twitch's real `{width}x{height}` template on
/// its CDN) and their expiry.
#[tokio::test]
async fn vod_list_items_carry_sized_thumbnails_and_expiry() {
    let mut body: Value = serde_json::from_str(&list_body(1).2).expect("json");
    body["data"]["user"]["videos"]["edges"][0]["node"]["previewThumbnailURL"] =
        json!("https://static-cdn.jtvnw.net/cf_vods/abc/thumb/thumb0-{width}x{height}.jpg");
    let stub = StubTwitch::start(vec![json_body(200, &body)]).await;
    let (status, json, _, _) = get(app_with_stub(&stub), "/x/channels/twitch/caedrel/videos").await;
    stub.shutdown();
    assert_eq!(status, StatusCode::OK, "vod list: {json}");
    let first = &json["items"][0];
    let thumbs = first["thumbnails"].as_array().expect("a list");
    assert_eq!(thumbs.len(), 3, "{first}");
    let middle = thumbs[1]["url"].as_str().expect("a URL");
    assert!(
        middle.contains("/twitch/cf_vods/abc/thumb/thumb0-640x360.jpg")
            && middle.contains("host=static-cdn.jtvnw.net"),
        "{middle}"
    );
    let created = first["createdAt"].as_i64().expect("createdAt");
    assert!(
        first["expiresAt"].as_i64().is_some_and(|at| at > created),
        "{first}"
    );
}
