//! Route tests for the Twitch VOD web pages (step twitch-vod-2): the VOD
//! page `/ui/tw/v/{id}` (metadata, expiry notice, slot, 404 and 503 pages)
//! and the "Past broadcasts" list on `/ui/tw/{login}`, with the Twitch
//! source pointed at a local GQL/usher stub. The ignored `net_` test goes
//! to a real recent VOD of a public channel.
//! Also the Twitch part of search (twitch-search-1), against the same stub.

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

/// A minimal GQL/usher stub: a queue of canned responses drawn in arrival
/// order; an empty queue answers 429 (throttling).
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

/// The three stub answers one `vod_playback` call consumes.
fn playback_queue() -> Vec<(u16, String, String)> {
    vec![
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
        ),
        json_body(
            200,
            &json!({ "data": { "videoPlaybackAccessToken": {
                "value": "{\"channel\":\"caedrel\"}", "signature": "abc123"
            } } }),
        ),
        (
            200,
            "application/vnd.apple.mpegurl".to_string(),
            "#EXTM3U\n\
             #EXT-X-STREAM-INF:BANDWIDTH=6000000,RESOLUTION=1920x1080\n\
             https://d3EXAMPLE.cloudfront.net/v/100/x/index-video-only.m3u8?sig=1&token=t&quality=1080p\n\
             #EXT-X-STREAM-INF:BANDWIDTH=256000\n\
             https://d3EXAMPLE.cloudfront.net/v/100/x/index-audio-only.m3u8?sig=1&token=t&quality=audio_only\n"
                .to_string(),
        ),
    ]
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

/// The web router whose Twitch source answers from the stub.
fn web_app_with_stub(stub: &StubTwitch) -> Router {
    web_router(twitch_state(stub, |stub| {
        TwitchSource::new(
            reqwest::Client::new(),
            url::Url::parse(&format!("{}/graphql", stub.endpoint)).expect("a valid stub url"),
        )
        .with_usher_base(
            url::Url::parse(&format!("{}/usher/", stub.endpoint)).expect("a valid usher url"),
        )
    }))
}

/// An `ApiState` with the given Twitch source and everything else stubbed.
fn twitch_state(
    stub: &StubTwitch,
    build: impl FnOnce(&StubTwitch) -> TwitchSource,
) -> ApiState<StubExtractor> {
    let relay_config = RelayConfig::default();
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
        twitch: Arc::new(build(stub)),
    }
}

fn web_router(state: ApiState<StubExtractor>) -> Router {
    web::router(state)
}

/// GETs the path and returns the status and the body as text.
async fn get_text(app: Router, path: &str) -> (StatusCode, String) {
    let response = app
        .oneshot(
            Request::builder()
                .uri(path)
                .body(axum::body::Body::empty())
                .expect("a valid request"),
        )
        .await
        .expect("the router responds");
    let status = response.status();
    let body = to_bytes(response.into_body(), 64 * 1024)
        .await
        .expect("the body collects");
    (status, String::from_utf8_lossy(&body).into_owned())
}

#[tokio::test]
async fn vod_page_renders_metadata_slot_and_expiry_notice() {
    let stub = StubTwitch::start(playback_queue()).await;
    let (status, body) = get_text(web_app_with_stub(&stub), "/ui/tw/v/100").await;
    stub.shutdown();
    assert_eq!(status, StatusCode::OK, "the VOD page renders: {status}");
    assert!(body.contains("Stream 100"), "the title is shown: {body}");
    assert!(
        body.contains(r#"href="/ui/tw/caedrel""#),
        "the channel links to the live page: {body}"
    );
    assert!(
        body.contains("expected to be available until") && body.contains("2027-01-13"),
        "the 60-day retention notice carries the expiry date: {body}"
    );
    assert!(body.contains("14:39:35"), "the length is shown: {body}");
    assert!(
        !body.contains("vod-muted"),
        "the source reports no muted segments, so no note: {body}"
    );
    assert!(
        body.contains(r#"id="player-slot""#)
            && body.contains(r#"data-twitch-vod="100""#)
            && body.contains(r#"data-player-src="/ui/static/twitch.js?v="#),
        "the slot carries the id and the island: {body}"
    );
    assert!(
        !body.contains("cloudfront") && !body.contains("ttvnw"),
        "the page never names a Twitch media host: {body}"
    );
}

#[tokio::test]
async fn vod_page_unknown_vod_is_a_friendly_404() {
    let stub = StubTwitch::start(vec![json_body(200, &json!({ "data": { "video": null } }))]).await;
    let (status, body) = get_text(web_app_with_stub(&stub), "/ui/tw/v/100").await;
    stub.shutdown();
    assert_eq!(status, StatusCode::NOT_FOUND, "a deleted VOD is a 404");
    assert!(
        body.contains("does not exist") && body.contains("deleted"),
        "the 404 page says what happened: {body}"
    );
    assert!(
        !body.contains("player-slot"),
        "no player on the 404: {body}"
    );
}

#[tokio::test]
async fn vod_page_throttled_upstream_is_a_friendly_503() {
    let stub = StubTwitch::start(vec![]).await;
    let (status, body) = get_text(web_app_with_stub(&stub), "/ui/tw/v/100").await;
    stub.shutdown();
    assert_eq!(
        status,
        StatusCode::SERVICE_UNAVAILABLE,
        "throttling gives the retry page"
    );
    assert!(
        body.contains("busy") && body.contains("try again"),
        "the 503 page asks to retry: {body}"
    );
    assert!(
        !body.contains("player-slot"),
        "no player on the retry page: {body}"
    );
}

#[tokio::test]
async fn vod_page_rejects_non_numeric_ids_without_upstream() {
    // An empty stub would 429 anything it is asked; the 404 page proves
    // no upstream request happened.
    let stub = StubTwitch::start(vec![]).await;
    let (status, body) = get_text(web_app_with_stub(&stub), "/ui/tw/v/abc").await;
    stub.shutdown();
    assert_eq!(status, StatusCode::NOT_FOUND, "a non-digit id is a 404");
    assert!(
        body.contains("does not exist"),
        "the same friendly 404 page: {body}"
    );
}

#[tokio::test]
async fn channel_page_lists_past_broadcasts_with_cursor_link() {
    let stub = StubTwitch::start(vec![list_body(31)]).await;
    let (status, body) = get_text(web_app_with_stub(&stub), "/ui/tw/caedrel").await;
    stub.shutdown();
    assert_eq!(status, StatusCode::OK, "the channel page renders");
    assert!(
        body.contains("Past broadcasts"),
        "the offline page lists broadcasts too: {body}"
    );
    assert!(
        body.contains(r#"href="/ui/tw/v/100""#) && body.contains("Stream 0"),
        "a row links to its VOD page: {body}"
    );
    assert!(
        body.contains("proxy.example") && !body.contains(r#"src="https://thumb.example"#),
        "thumbnails come from the image proxy, not Twitch: {body}"
    );
    assert!(
        body.contains("480x270"),
        "the thumbnail placeholder is expanded: {body}"
    );
    assert!(
        body.contains(r#"href="/ui/tw/caedrel?cursor=o30""#),
        "the next page is a plain cursor link: {body}"
    );
    assert!(
        !body.contains("player-slot"),
        "the list adds no player to the offline page: {body}"
    );
}

#[tokio::test]
async fn cursor_page_renders_and_a_failing_list_leaves_the_page_intact() {
    // Offset cursor `o30` over 40 nodes: the page shows rows 30..39.
    let stub = StubTwitch::start(vec![list_body(40)]).await;
    let (status, body) = get_text(web_app_with_stub(&stub), "/ui/tw/caedrel?cursor=o30").await;
    stub.shutdown();
    assert_eq!(status, StatusCode::OK, "the cursor page renders");
    assert!(
        body.contains("Stream 30"),
        "the list shows its rows: {body}"
    );

    let stub = StubTwitch::start(vec![json_body(200, &json!({ "data": { "user": null } }))]).await;
    let (status, body) = get_text(web_app_with_stub(&stub), "/ui/tw/nosuchuser").await;
    stub.shutdown();
    assert_eq!(
        status,
        StatusCode::OK,
        "an unknown login is still the offline page"
    );
    assert!(
        body.contains("not live"),
        "the offline notice remains: {body}"
    );
    assert!(
        !body.contains("Past broadcasts"),
        "a failed list leaves the page without the section: {body}"
    );
}

#[tokio::test]
async fn twitch_vods_stay_out_of_the_piped_endpoints() {
    // The VOD id is a YouTube-shaped number: the Piped endpoints must
    // answer from the stub extractor and never mention Twitch or the
    // VOD routes.
    let stub = StubTwitch::start(vec![]).await;
    let app = api::router(twitch_state(&stub, |stub| {
        TwitchSource::new(
            reqwest::Client::new(),
            url::Url::parse(&format!("{}/graphql", stub.endpoint)).expect("a valid stub url"),
        )
    }));
    for path in [
        "/api/v1/streams/100",
        "/api/v1/videos/100",
        "/api/v1/search?q=100",
        "/api/v1/channels/100",
    ] {
        let (status, body) = get_text(app.clone(), path).await;
        assert!(
            !status.is_server_error(),
            "the endpoint answers {path}: {status}"
        );
        assert!(
            !body.to_ascii_lowercase().contains("twitch"),
            "{path} never mentions twitch: {body}"
        );
    }
    stub.shutdown();
}

/// The real thing: the newest VOD of a public channel, rendered by the
/// page handler with the real source. Only our own endpoints may appear
/// in the HTML.
#[tokio::test]
#[ignore = "requires network access to Twitch"]
async fn net_twitch_vod_page() {
    let source = TwitchSource::web();
    let page = source
        .list_vods("Caedrel", None)
        .await
        .expect("the vod list works");
    let vod = page.items.first().expect("the channel has vods");
    let id = vod.id.clone();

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
        twitch: Arc::new(TwitchSource::web()),
    };
    let (status, body) = get_text(web::router(state), &format!("/ui/tw/v/{id}")).await;
    assert_eq!(status, StatusCode::OK, "the VOD page renders: {status}");
    assert!(
        body.contains(r#"data-twitch-vod=""#) && body.contains("expected to be available until"),
        "the page shows the real VOD with its expiry notice"
    );
    assert!(
        !body.contains("cloudfront") && !body.contains("ttvnw") && !body.contains("jtvnw"),
        "the page names no Twitch media host"
    );
}

/// 12-11: Twitch's real template is `{width}x{height}` on its CDN; the
/// channel page fills it and routes it through the proxy's Twitch route
/// (the image route does not serve Twitch's CDN).
#[tokio::test]
async fn channel_page_fills_the_real_twitch_thumbnail_template() {
    let mut body: Value = serde_json::from_str(&list_body(1).2).expect("json");
    body["data"]["user"]["videos"]["edges"][0]["node"]["previewThumbnailURL"] =
        json!("https://static-cdn.jtvnw.net/cf_vods/abc/thumb/thumb0-{width}x{height}.jpg");
    let stub = StubTwitch::start(vec![json_body(200, &body)]).await;
    let (status, page) = get_text(web_app_with_stub(&stub), "/ui/tw/caedrel").await;
    stub.shutdown();
    assert_eq!(status, StatusCode::OK);
    assert!(
        page.contains("/twitch/cf_vods/abc/thumb/thumb0-480x270.jpg"),
        "filled and on the Twitch route: {page}"
    );
    assert!(!page.contains("{width}"), "no unfilled template: {page}");
}

/// ux-2: a live channel the visitor does not follow (or a visitor without an
/// account) gets the live page with the player, from Twitch's own answer.
#[tokio::test]
async fn channel_page_plays_a_live_channel_nobody_follows() {
    let live_user = json!({ "data": { "users": [{
        "id": "10",
        "login": "caedrel",
        "displayName": "Caedrel",
        "stream": {
            "id": "1",
            "title": "Climbing today",
            "viewersCount": 4200,
            "createdAt": "2026-12-20T06:38:51Z",
            "type": "live"
        }
    }] }, "errors": [] });
    let stub = StubTwitch::start(vec![list_body(1), json_body(200, &live_user)]).await;
    let (status, body) = get_text(web_app_with_stub(&stub), "/ui/tw/caedrel").await;
    stub.shutdown();
    assert_eq!(status, StatusCode::OK, "the live page renders");
    assert!(
        body.contains(r#"id="player-slot""#),
        "a live channel gets the player: {body}"
    );
    assert!(
        body.contains("Climbing today") && body.contains("Caedrel"),
        "the stream title and display name are shown: {body}"
    );
    assert!(!body.contains("not live"), "no offline notice: {body}");
}

/// One Twitch search answer (twitch-search-1), written by hand in the
/// live endpoint's shape: one live stream and its channel.
fn search_answer() -> (u16, String, String) {
    json_body(
        200,
        &json!({ "data": {
            "searchUsers": { "edges": [ { "node": {
                "id": "9", "login": "caedrel", "displayName": "Caedrel",
                "profileImageURL": "https://static-cdn.jtvnw.net/a.png",
                "followers": { "totalCount": 1500 }, "stream": { "id": "1" } } } ] },
            "searchStreams": { "edges": [ { "node": {
                "id": "1", "title": "worlds watch party", "viewersCount": 4200,
                "previewImageURL": "https://static-cdn.jtvnw.net/p.jpg",
                "game": { "displayName": "League of Legends" },
                "broadcaster": { "id": "9", "login": "caedrel", "displayName": "Caedrel" } } } ] }
        } }),
    )
}

#[tokio::test]
async fn search_with_twitch_shows_streams_and_channels() {
    let stub = StubTwitch::start(vec![search_answer()]).await;
    let (status, body) = get_text(
        web_app_with_stub(&stub),
        "/ui/search?q=caedrel&source=twitch",
    )
    .await;
    stub.shutdown();
    assert_eq!(status, StatusCode::OK);
    assert!(
        body.contains("worlds watch party"),
        "the live stream: {body}"
    );
    assert!(body.contains("1.5K followers"), "the channel: {body}");
    assert!(body.contains(r#"href="/ui/tw/caedrel""#));
    assert!(
        body.contains(r#"class="active" href="/ui/search?q=caedrel&amp;filter=videos&amp;source=twitch" aria-current="page">Twitch"#),
        "the Twitch button is marked: {body}"
    );
    assert!(
        !body.contains("search-filters"),
        "no YouTube result types on Twitch"
    );
}

#[tokio::test]
async fn search_all_loads_the_twitch_row_after_the_page() {
    let stub = StubTwitch::start(vec![search_answer()]).await;
    let app = web_app_with_stub(&stub);
    let (status, page) = get_text(app.clone(), "/ui/search?q=caedrel").await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        page.contains(r#"hx-get="/ui/search/twitch?q=caedrel&amp;filter=videos""#),
        "the row loads after the page: {page}"
    );
    assert!(
        !page.contains("worlds watch party"),
        "the page itself does not wait on Twitch"
    );
    let (status, row) = get_text(app, "/ui/search/twitch?q=caedrel&filter=videos").await;
    stub.shutdown();
    assert_eq!(status, StatusCode::OK);
    assert!(
        row.contains("On Twitch") && row.contains("worlds watch party"),
        "{row}"
    );
}

#[tokio::test]
async fn a_failing_twitch_search_leaves_youtube_alone() {
    // An empty stub queue answers 429.
    let stub = StubTwitch::start(Vec::new()).await;
    let app = web_app_with_stub(&stub);
    let (status, row) = get_text(app.clone(), "/ui/search/twitch?q=caedrel").await;
    assert_eq!(status, StatusCode::OK);
    assert!(row.trim().is_empty(), "no row: {row}");
    let (status, page) = get_text(app, "/ui/search?q=caedrel&source=twitch").await;
    stub.shutdown();
    assert_eq!(status, StatusCode::OK);
    assert!(page.contains("Twitch search is unavailable"), "{page}");
}
