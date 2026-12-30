//! Route tests for the SABR serving layer (yt-sabr-3b): the `/streams`
//! wiring for SABR-only videos, and the signed `/proxy/sabr/...` segment
//! routes (init and media segments, ranges, HEAD, refusal of bad
//! signatures, expired or foreign sids, and the upstream-error mapping).
//! Everything runs against a fake segment source — no SABR session.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Method, Request, StatusCode, header};
use bytes::Bytes;
use tokio::time::Instant;

use extractor::{ExtractError, Extractor};
use model::channel::{Channel, ChannelTabPage, StreamsPage};
use model::comments::CommentsPage;
use model::music_search::MusicSearchKind;
use model::playlist::Playlist;
use model::search::{SearchFilter, SearchResult};
use model::streams::{PipedStream, Streams};
use model::video_id::VideoId;
use sabr::{FormatDescription, FormatId, FormatKey, StreamError, TableLimits, TimelineEntry};

use api::{AccountsSettings, ApiState, ChannelFeedCache, SabrSegmentSource, SabrServe};
use relay::RelayConfig;
use tower::ServiceExt;

const ID: &str = "aaaaaaaaaaa";
const ID_PLAIN: &str = "bbbbbbbbbbb";
/// SABR-only as YouTube actually answers it (rustypipe patch 10): the
/// formats are there, each with an empty URL.
const ID_URLLESS: &str = "ccccccccccc";
/// A signed-in web answer: URL-less SABR formats and the muxed itag 18,
/// which alone has a link.
const ID_MUXED: &str = "ddddddddddd";
/// A sentinel for the SABR inputs: it may never appear in any response.
const SABR_SENTINEL: &str = "SENTINEL-USTREAMER-CONFIG";

/// `[ID]` is SABR-only (no plain adaptive streams, SABR inputs set),
/// `[ID_PLAIN]` has ordinary adaptive streams.
struct SabrStubExtractor;

impl Extractor for SabrStubExtractor {
    async fn streams(&self, video_id: &VideoId) -> Result<Streams, ExtractError> {
        match video_id.as_str() {
            ID => Ok(Streams {
                title: Some("No plain streams".to_string()),
                duration: 10,
                server_abr_streaming_url: Some(format!(
                    "https://sabr.example/x?sig={SABR_SENTINEL}"
                )),
                video_playback_ustreamer_config: Some(SABR_SENTINEL.to_string()),
                ..Streams::default()
            }),
            ID_URLLESS => Ok(Streams {
                title: Some("URL-less formats".to_string()),
                duration: 10,
                server_abr_streaming_url: Some(format!(
                    "https://sabr.example/x?sig={SABR_SENTINEL}"
                )),
                video_playback_ustreamer_config: Some(SABR_SENTINEL.to_string()),
                video_streams: vec![PipedStream {
                    url: Some(String::new()),
                    mime_type: Some("video/mp4".into()),
                    video_only: true,
                    itag: 137,
                    width: 1_280,
                    height: 720,
                    ..Default::default()
                }],
                audio_streams: vec![PipedStream {
                    url: Some(String::new()),
                    mime_type: Some("audio/mp4".into()),
                    itag: 140,
                    ..Default::default()
                }],
                ..Streams::default()
            }),
            ID_MUXED => Ok(Streams {
                title: Some("Muxed link only".to_string()),
                duration: 10,
                server_abr_streaming_url: Some(format!(
                    "https://sabr.example/x?sig={SABR_SENTINEL}"
                )),
                video_playback_ustreamer_config: Some(SABR_SENTINEL.to_string()),
                video_streams: vec![
                    PipedStream {
                        url: Some(String::new()),
                        mime_type: Some("video/mp4".into()),
                        video_only: true,
                        itag: 137,
                        width: 1_280,
                        height: 720,
                        ..Default::default()
                    },
                    PipedStream {
                        url: Some("https://www.youtube.com/videoplayback?itag=18".into()),
                        mime_type: Some("video/mp4".into()),
                        video_only: false,
                        itag: 18,
                        width: 640,
                        height: 360,
                        ..Default::default()
                    },
                ],
                audio_streams: vec![PipedStream {
                    url: Some(String::new()),
                    mime_type: Some("audio/mp4".into()),
                    itag: 140,
                    ..Default::default()
                }],
                ..Streams::default()
            }),
            ID_PLAIN => Ok(Streams {
                title: Some("Plain".to_string()),
                duration: 10,
                video_streams: vec![PipedStream {
                    url: Some("https://www.youtube.com/videoplayback?itag=137".into()),
                    mime_type: Some("video/mp4".into()),
                    codec: Some("avc1.640028".into()),
                    video_only: true,
                    itag: 137,
                    bitrate: 1_000_000,
                    width: 1_280,
                    height: 720,
                    fps: 30,
                    ..Default::default()
                }],
                ..Streams::default()
            }),
            _ => Err(ExtractError::NotFound),
        }
    }

    async fn comments(&self, _video_id: &VideoId) -> Result<CommentsPage, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn comments_next(
        &self,
        _video_id: &VideoId,
        _nextpage: &str,
    ) -> Result<CommentsPage, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn search(
        &self,
        _query: &str,
        _filter: SearchFilter,
    ) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn search_next(&self, _token: &str) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn music_search(
        &self,
        _query: &str,
        _kind: MusicSearchKind,
    ) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn music_search_next(&self, _token: &str) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn suggestions(&self, _query: &str) -> Result<Vec<String>, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn channel(&self, _id: &str) -> Result<Channel, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn channel_by_name(&self, _name: &str) -> Result<Channel, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn channel_next(&self, _id: &str, _nextpage: &str) -> Result<StreamsPage, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn channel_tab(
        &self,
        _data: &str,
        _nextpage: Option<&str>,
    ) -> Result<ChannelTabPage, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn playlist(&self, _id: &str) -> Result<Playlist, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn playlist_next(&self, _id: &str, _nextpage: &str) -> Result<StreamsPage, ExtractError> {
        Err(ExtractError::NotFound)
    }
}

/// The body of every fake segment.
const FAKE_SEGMENT: &[u8] = b"0123456789ABCDEF";

/// A fake stream source with one video format, optionally failing.
struct FakeSource {
    fail: Option<StreamError>,
}

impl SabrSegmentSource for FakeSource {
    fn get_init(
        &self,
        _format: &FormatId,
    ) -> Pin<Box<dyn Future<Output = Result<Bytes, StreamError>> + Send + '_>> {
        let result = self.answer();
        Box::pin(async move { result })
    }

    fn get_segment(
        &self,
        _format: &FormatId,
        _sequence: i64,
    ) -> Pin<Box<dyn Future<Output = Result<Bytes, StreamError>> + Send + '_>> {
        let result = self.answer();
        Box::pin(async move { result })
    }

    fn formats(&self) -> Vec<FormatDescription> {
        vec![FormatDescription {
            key: FormatKey {
                itag: 137,
                last_modified: 1_700,
            },
            xtags: String::new(),
            mime_type: Some("video/mp4".to_string()),
            bitrate_bps: Some(4_000_000),
            has_init: true,
            init_segment: Some(Bytes::from_static(b"INIT")),
            timeline: vec![TimelineEntry {
                sequence: 0,
                start_ms: 0,
                duration_ms: 5_000,
                byte_len: None,
            }],
        }]
    }

    fn is_idle(&self, _idle_timeout: std::time::Duration, _now: Instant) -> bool {
        false
    }
}

impl FakeSource {
    fn answer(&self) -> Result<Bytes, StreamError> {
        match &self.fail {
            Some(error) => Err(error.clone()),
            None => Ok(Bytes::from_static(FAKE_SEGMENT)),
        }
    }
}

/// A test state: the stub extractor, no database, and the SABR serving
/// state with generous limits (the table itself is 3a's; its refusal is
/// covered there). `hash_secret` switches the URL signing.
fn state(hash_secret: Option<&str>) -> ApiState<SabrStubExtractor> {
    let relay_config = RelayConfig::default();
    ApiState {
        extractor: Arc::new(SabrStubExtractor),
        public_url_proxy_base: "https://example.com/proxy".to_string(),
        public_url: "https://example.com".to_string(),
        hash_secret: hash_secret.map(str::to_string),
        sponsorblock: Arc::new(relay::SponsorBlockClient::new(relay_config.clone())),
        dearrow: Arc::new(relay::DeArrowClient::new(relay_config.clone())),
        ryd: Arc::new(relay::RydClient::new(relay_config.clone())),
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
        sabr: Arc::new(SabrServe::new(
            TableLimits {
                max_streams_total: 8,
                max_streams_per_user: 4,
                max_guest_streams: 8,
                idle_timeout: std::time::Duration::from_secs(120),
            },
            false,
            extractor::SabrPlayerClient::Ios,
        )),
        db: None,
        accounts: AccountsSettings {
            registration_enabled: false,
            session_ttl_secs: 86_400,
        },
        feed_cache: ChannelFeedCache::new(),
        twitch: Arc::new(api::TwitchSource::web()),
    }
}

/// Register a fake source for the anonymous owner bucket an address-less
/// oneshot request lands in, and return its sid.
async fn register(state: &ApiState<SabrStubExtractor>, source: FakeSource) -> String {
    state
        .sabr
        .register_fake("anon-unknown".to_string(), &video_id(), Arc::new(source))
}

fn video_id() -> VideoId {
    VideoId::try_new(ID).expect("a valid id")
}

/// A signed segment URL (as the manifest would embed it) for this state.
fn url_for(state: &ApiState<SabrStubExtractor>, sid: &str, media: &str) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    api::signed_sabr_url(
        "/proxy",
        sid,
        137,
        1_700,
        media,
        state.hash_secret.as_deref(),
        now,
    )
}

/// Send one request and return status, headers and body.
async fn send(
    router: Router,
    method: Method,
    path: &str,
    range: Option<&str>,
) -> (StatusCode, HeaderMap, Vec<u8>) {
    let mut builder = Request::builder().method(method).uri(path);
    if let Some(range) = range {
        builder = builder.header(header::RANGE, range);
    }
    let request = builder.body(Body::empty()).expect("the request builds");
    let response = router.oneshot(request).await.expect("the request runs");
    let status = response.status();
    let headers = response.headers().clone();
    let body = to_bytes(response.into_body(), 64 * 1024)
        .await
        .expect("the body reads");
    (status, headers, body.to_vec())
}

#[tokio::test]
async fn sabr_only_video_gets_the_dash_url_only() {
    let router = api::router(state(None));
    let (status, _, body) = send(router, Method::GET, &format!("/streams/{ID}"), None).await;
    assert_eq!(status, StatusCode::OK);
    let text = String::from_utf8(body).expect("valid UTF-8");
    let json: serde_json::Value = serde_json::from_str(&text).expect("valid JSON");
    assert_eq!(
        json["dash"].as_str(),
        Some("https://example.com/x/dash/aaaaaaaaaaa.mpd"),
        "the Piped dash field points at our own manifest route"
    );
    assert!(
        !text.contains(SABR_SENTINEL),
        "the SABR inputs never travel to the client"
    );
    assert!(
        text.to_lowercase().find("sabr").is_none(),
        "the JSON says nothing about SABR: {text}"
    );
}

/// fix-sabr-only: a SABR-only answer keeps its formats with an empty URL;
/// it is still recognised as SABR-only (the dash field is our manifest).
/// Empty lists, the shape the test above uses, never come from YouTube.
#[tokio::test]
async fn url_less_formats_count_as_sabr_only() {
    let router = api::router(state(None));
    let (status, _, body) =
        send(router, Method::GET, &format!("/streams/{ID_URLLESS}"), None).await;
    assert_eq!(status, StatusCode::OK);
    let json: serde_json::Value = serde_json::from_slice(&body).expect("valid JSON");
    assert_eq!(
        json["dash"].as_str(),
        Some("https://example.com/x/dash/ccccccccccc.mpd"),
        "{json}"
    );
}

/// x-streams-viewer: a signed-in answer's only link is the muxed itag 18,
/// which no DASH manifest can use, so its dash field is our manifest too
/// (the rule of /x/dash itself, fix-plain-404), in /streams and /x/streams.
#[tokio::test]
async fn a_muxed_link_alone_gets_the_dash_url() {
    for path in [
        format!("/streams/{ID_MUXED}"),
        format!("/x/streams/youtube/{ID_MUXED}"),
    ] {
        let router = api::router(state(None));
        let (status, _, body) = send(router, Method::GET, &path, None).await;
        assert_eq!(status, StatusCode::OK, "{path}");
        let json: serde_json::Value = serde_json::from_slice(&body).expect("valid JSON");
        assert_eq!(
            json["dash"].as_str(),
            Some("https://example.com/x/dash/ddddddddddd.mpd"),
            "{path}: {json}"
        );
    }
}

#[tokio::test]
async fn plain_video_json_stays_untouched() {
    let router = api::router(state(None));
    let (status, _, body) = send(router, Method::GET, &format!("/streams/{ID_PLAIN}"), None).await;
    assert_eq!(status, StatusCode::OK);
    let text = String::from_utf8(body).expect("valid UTF-8");
    let json: serde_json::Value = serde_json::from_str(&text).expect("valid JSON");
    assert!(
        json["videoStreams"]
            .as_array()
            .is_some_and(|streams| !streams.is_empty()),
        "the plain streams are handed out unchanged"
    );
    assert!(
        !text.contains("/x/dash/"),
        "a video with plain streams is not pushed to the SABR manifest"
    );
}

#[tokio::test]
async fn init_and_segment_are_served_signed() {
    let state = state(Some("route-test-secret"));
    let sid = register(&state, FakeSource { fail: None }).await;
    let router = api::router(state.clone());

    let (status, headers, body) = send(
        router.clone(),
        Method::GET,
        &url_for(&state, &sid, "init"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the init segment serves");
    assert_eq!(body, FAKE_SEGMENT);
    assert_eq!(headers[header::CONTENT_TYPE], "video/mp4");
    assert_eq!(headers[header::CACHE_CONTROL], "no-store");
    assert_eq!(headers[header::ACCEPT_RANGES], "bytes");

    let (status, _, body) = send(
        router.clone(),
        Method::GET,
        &url_for(&state, &sid, "7"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "a media segment serves");
    assert_eq!(body, FAKE_SEGMENT);

    // HEAD: the same headers, no body.
    let (status, headers, body) = send(
        router.clone(),
        Method::HEAD,
        &url_for(&state, &sid, "7"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.is_empty(), "HEAD carries no body");
    assert_eq!(
        headers[header::CONTENT_LENGTH],
        FAKE_SEGMENT.len().to_string()
    );

    // A partial read of an in-memory segment.
    let (status, headers, body) = send(
        router,
        Method::GET,
        &url_for(&state, &sid, "7"),
        Some("bytes=2-5"),
    )
    .await;
    assert_eq!(status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(body, &FAKE_SEGMENT[2..6]);
    assert_eq!(
        headers[header::CONTENT_RANGE],
        format!("bytes 2-5/{}", FAKE_SEGMENT.len())
    );
}

#[tokio::test]
async fn bad_signature_expiry_or_owner_is_always_refused() {
    let state = state(Some("route-test-secret"));
    let sid = register(&state, FakeSource { fail: None }).await;
    let router = api::router(state.clone());

    let tampered = url_for(&state, &sid, "7").replace("&qhash=", "&qhash=deadbeef&x=");
    let (status, _, _) = send(router.clone(), Method::GET, &tampered, None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "a wrong hash is refused");

    let expired = format!("/proxy/sabr/{sid}/137_1700/7?expire=1&qhash=00000000");
    let (status, _, _) = send(router.clone(), Method::GET, &expired, None).await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "an expired link is refused"
    );

    let (status, _, _) = send(
        router.clone(),
        Method::GET,
        &format!("/proxy/sabr/{sid}/137_1700/7"),
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "a link without expiry is refused"
    );

    let (status, _, _) = send(
        router.clone(),
        Method::GET,
        &url_for(&state, "ffffffffffffffffffffffffffffffff", "7"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "an unknown sid is a 404");

    // A sid opened for a signed-in user is not the anonymous bucket's.
    let foreign_sid = state.sabr.register_fake(
        "u42".to_string(),
        &video_id(),
        Arc::new(FakeSource { fail: None }),
    );
    let (status, _, _) = send(
        router,
        Method::GET,
        &url_for(&state, &foreign_sid, "7"),
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "another owner's sid answers exactly like an unknown one"
    );
}

#[tokio::test]
async fn unsatisfiable_range_gets_416() {
    let state = state(None);
    let sid = register(&state, FakeSource { fail: None }).await;
    let url = url_for(&state, &sid, "7");
    let router = api::router(state);
    let (status, headers, _) = send(router, Method::GET, &url, Some("bytes=999-")).await;
    assert_eq!(status, StatusCode::RANGE_NOT_SATISFIABLE);
    assert_eq!(
        headers[header::CONTENT_RANGE],
        format!("bytes */{}", FAKE_SEGMENT.len())
    );
}

#[tokio::test]
async fn stream_errors_map_to_http_statuses() {
    let cases: Vec<(StreamError, StatusCode)> = vec![
        (StreamError::NotFound, StatusCode::NOT_FOUND),
        (StreamError::Timeout, StatusCode::GATEWAY_TIMEOUT),
        (
            StreamError::SessionFailed(sabr::SabrSessionError::Stalled),
            StatusCode::BAD_GATEWAY,
        ),
        (
            StreamError::Protected {
                status: 403,
                max_retries: 0,
            },
            StatusCode::BAD_GATEWAY,
        ),
        (StreamError::InitUnavailable, StatusCode::BAD_GATEWAY),
    ];
    for (error, expected) in cases {
        let state = state(None);
        let sid = register(
            &state,
            FakeSource {
                fail: Some(error.clone()),
            },
        )
        .await;
        let router = api::router(state.clone());
        let url = url_for(&state, &sid, "7");
        let (status, _, body) = send(router.clone(), Method::GET, &url, None).await;
        assert_eq!(status, expected, "the error maps to its status");
        let text = String::from_utf8_lossy(&body);
        assert!(
            !text.contains(&sid) && !text.contains(SABR_SENTINEL),
            "the error body carries neither the sid nor session detail: {text}"
        );
    }
}

#[tokio::test]
async fn garbage_format_or_segment_is_not_found() {
    let state = state(None);
    let sid = register(&state, FakeSource { fail: None }).await;
    let router = api::router(state);
    let (status, _, _) = send(
        router.clone(),
        Method::GET,
        &format!("/proxy/sabr/{sid}/not-a-format/7"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _, _) = send(
        router,
        Method::GET,
        &format!("/proxy/sabr/{sid}/137_1700/not-a-number"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn manifest_route_404s_a_sabr_only_video_without_a_session() {
    // Opening a real SABR session would need the network; without one the
    // manifest handler has nothing to build, and a SABR-only video has no
    // plain fallback either: a clean 404 that names nothing.
    let router = api::router(state(None));
    let (status, _, body) = send(router, Method::GET, &format!("/x/dash/{ID}.mpd"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let text = String::from_utf8_lossy(&body);
    assert!(
        !text.contains(SABR_SENTINEL),
        "the error names no SABR detail: {text}"
    );
}

#[tokio::test]
async fn manifest_route_serves_the_plain_mpd_for_plain_videos() {
    // The SABR branch must not disturb the existing behaviour: a video
    // with ordinary adaptive streams still gets the plain MPD.
    let router = api::router(state(None));
    let (status, headers, body) = send(
        router,
        Method::GET,
        &format!("/x/dash/{ID_PLAIN}.mpd"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::CONTENT_TYPE], "application/dash+xml");
    let text = String::from_utf8(body).expect("valid UTF-8");
    assert!(text.starts_with("<?xml"), "an MPD document");
}

/// api-app-3 (A4): a stream opened by a signed-in viewer is served to that
/// viewer's `Authorization: Bearer` header, sent with every request. The
/// signed URL alone, or another session's header, is not enough.
#[tokio::test]
#[ignore = "requires test database"]
async fn a_signed_in_viewers_segments_need_their_bearer_token() {
    let test_db = db::TestDb::new().await;
    let mut state = state(Some("route-test-secret"));
    state.db = Some(test_db.db().clone());
    let mut owners = Vec::new();
    for name in ["alice", "bob"] {
        let user = test_db.db().create_user(name, "hash", false).await;
        let user = user.expect("the user is created");
        let hash = auth::hash_token(name);
        let session = test_db.db().create_session(user.id, &hash, 3_600).await;
        session.expect("the session is created");
        owners.push(format!("u{}", user.id));
    }
    let source = Arc::new(FakeSource { fail: None });
    let sid = state
        .sabr
        .register_fake(owners[0].clone(), &video_id(), source);
    let url = url_for(&state, &sid, "7");
    let router = api::router(state);

    let cases = [
        (Some("Bearer alice"), StatusCode::PARTIAL_CONTENT),
        (Some("Bearer bob"), StatusCode::NOT_FOUND),
        (None, StatusCode::NOT_FOUND),
    ];
    for (authorization, expected) in cases {
        let mut request = Request::builder()
            .uri(&url)
            .header(header::RANGE, "bytes=2-5");
        if let Some(value) = authorization {
            request = request.header(header::AUTHORIZATION, value);
        }
        let request = request.body(Body::empty()).expect("the request builds");
        let response = router.clone().oneshot(request).await;
        let status = response.expect("the request runs").status();
        assert_eq!(status, expected, "{authorization:?}");
    }
    test_db.drop_schema().await;
}

/// A fake source whose session announced a wait (sabr-hold).
struct HoldSource {
    until: Instant,
    ad_break: bool,
}

impl SabrSegmentSource for HoldSource {
    fn get_init(
        &self,
        _format: &FormatId,
    ) -> Pin<Box<dyn Future<Output = Result<Bytes, StreamError>> + Send + '_>> {
        Box::pin(async { Err(StreamError::NotFound) })
    }

    fn get_segment(
        &self,
        _format: &FormatId,
        _sequence: i64,
    ) -> Pin<Box<dyn Future<Output = Result<Bytes, StreamError>> + Send + '_>> {
        Box::pin(async { Err(StreamError::NotFound) })
    }

    fn formats(&self) -> Vec<FormatDescription> {
        Vec::new()
    }

    fn is_idle(&self, _idle_timeout: std::time::Duration, _now: Instant) -> bool {
        false
    }

    fn server_wait_until(&self) -> Option<Instant> {
        (self.until > Instant::now()).then_some(self.until)
    }

    fn ad_break_scheduled(&self) -> bool {
        self.ad_break
    }
}

/// sabr-hold: the player learns how long YouTube holds the viewer's video
/// and whether it is an ad break; without an open stream or wait, 0.
#[tokio::test]
async fn the_hold_route_tells_the_wait_left() {
    let state = state(None);
    let router = api::router(state.clone());
    let path = format!("/x/sabr-hold/{ID}");

    let (status, headers, body) = send(router.clone(), Method::GET, &path, None).await;
    assert_eq!(status, StatusCode::OK, "answered without a stream");
    assert_eq!(headers[header::CACHE_CONTROL], "private, no-store");
    let json: serde_json::Value = serde_json::from_slice(&body).expect("valid JSON");
    assert_eq!(json, serde_json::json!({"holdMs": 0, "adBreak": false}));

    state.sabr.register_fake(
        "anon-unknown".to_string(),
        &video_id(),
        Arc::new(HoldSource {
            until: Instant::now() + std::time::Duration::from_secs(4),
            ad_break: true,
        }),
    );
    let (status, _, body) = send(router.clone(), Method::GET, &path, None).await;
    assert_eq!(status, StatusCode::OK, "answered with a waiting stream");
    let json: serde_json::Value = serde_json::from_slice(&body).expect("valid JSON");
    let hold_ms = json["holdMs"].as_u64().expect("holdMs is a number");
    assert!(
        (3_000..=4_000).contains(&hold_ms),
        "the wait left: {hold_ms}"
    );
    assert_eq!(json["adBreak"], true, "the wait is an ad break");

    let (status, _, _) = send(router, Method::GET, "/x/sabr-hold/not-an-id", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "a bad id is refused");
}
