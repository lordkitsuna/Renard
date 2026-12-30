//! Live end-to-end test of the SABR serving layer (yt-sabr-3b2): a real
//! anonymous SABR session for one stable video, served through our own
//! axum router exactly as a player would drive it —
//! `/x/dash/{id}.mpd`, then the signed init and segment URLs the MPD
//! embeds (init + 3 audio + 3 video segments, valid fMP4 boxes), a
//! Range request (206 + Content-Range), and a seek (a segment far into
//! the video served through the same route). Nothing here skips
//! silently: if YouTube serves no SABR session after one retry the
//! test fails loudly with the transport error.
//!
//! Run with
//! `cargo test -p server --test net_sabr_http -- --ignored net_ --nocapture`.

use std::sync::Arc;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Method, Request, StatusCode, header};
use tower::ServiceExt;

use extractor::RustyPipeExtractor;
use sabr::TableLimits;

use api::{AccountsSettings, ApiState, ChannelFeedCache, SabrServe};
use relay::RelayConfig;

/// The 3a net test's video (verified SABR-capable, 2026-11-30).
const VIDEO_ID: &str = "dQw4w9WgXcQ";
/// The serving secret for this run (a test constant, not a real secret).
const TEST_SECRET: &str = "net-sabr-http-secret";
/// Segments fetched per media type.
const SEGMENTS_PER_FORMAT: usize = 3;
/// Bytes requested by the Range request.
const RANGE_PREFIX_BYTES: u64 = 100;
/// Safety margin: how far from the manifest's last video segment the
/// seek target sits (the manifest may top the server-known timeline up
/// to the video duration, and those extra rows may have no upstream).
const SEEK_MARGIN: usize = 5;
/// Extra manifest fetches after the first, used only while a track kind
/// is still missing (the session may still be receiving init pushes).
const MAX_MANIFEST_ATTEMPTS: usize = 2;
/// Seconds to wait before a refetch.
const REFETCH_WAIT_SECS: u64 = 10;
/// YouTube sometimes answers the player with plain adaptive URLs (no
/// `serverAbrStreamingUrl`); the route then serves the plain DASH MPD,
/// which is not this test's subject. The player response is refetched
/// this many times before the run fails; a run that never gets a SABR
/// player response fails, it never passes silently.
const MAX_PLAIN_RESPONSE_ATTEMPTS: usize = 3;

/// The live run's player client: botguard off (the default) keeps the
/// anonymous IOS path; with `RENARD_BOTGUARD_BIN` set (yt-sabr-4b) the
/// extractor mints PO tokens and fetches the SABR player response with
/// `RENARD_SABR_PLAYER_CLIENT` (`mweb`, the default, or `desktop`).
fn live_extractor() -> (RustyPipeExtractor, extractor::SabrPlayerClient) {
    let storage = std::path::Path::new(".agent-tmp/rp-storage");
    let Some(bin) = std::env::var_os("RENARD_BOTGUARD_BIN") else {
        let extractor = RustyPipeExtractor::new(storage).expect("rustypipe client builds");
        return (extractor, extractor::SabrPlayerClient::Ios);
    };
    let name = std::env::var("RENARD_SABR_PLAYER_CLIENT").unwrap_or_else(|_| "mweb".into());
    let client = match name.as_str() {
        "mweb" => extractor::SabrPlayerClient::Mweb,
        "desktop" => extractor::SabrPlayerClient::Desktop,
        other => panic!("RENARD_SABR_PLAYER_CLIENT must be mweb or desktop, got {other:?}"),
    };
    let config = extractor::BotguardConfig {
        bin: bin.into(),
        snapshot_file: storage.join("bg_snapshot.bin"),
    };
    let extractor = RustyPipeExtractor::with_botguard(storage, config, client)
        .expect("rustypipe client with botguard builds");
    println!("  botguard on, SABR player client {name}");
    (extractor, client)
}

/// A test state with the REAL extractor and a REAL SABR table.
fn state() -> ApiState<RustyPipeExtractor> {
    let relay_config = RelayConfig::default();
    let (extractor, sabr_client) = live_extractor();
    ApiState {
        extractor: Arc::new(extractor),
        public_url_proxy_base: "https://example.com/proxy".to_string(),
        public_url: "https://example.com".to_string(),
        hash_secret: Some(TEST_SECRET.to_string()),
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
        sabr: Arc::new(SabrServe::new(TableLimits::default(), true, sabr_client)),
        db: None,
        accounts: AccountsSettings {
            registration_enabled: false,
            session_ttl_secs: 86_400,
        },
        feed_cache: ChannelFeedCache::new(),
        twitch: Arc::new(api::TwitchSource::web()),
    }
}

/// Send one request and return status, headers and body.
async fn send(
    router: &Router,
    method: Method,
    path: &str,
    range: Option<&str>,
) -> (StatusCode, HeaderMap, Vec<u8>) {
    let mut builder = Request::builder().method(method).uri(path);
    if let Some(range) = range {
        builder = builder.header(header::RANGE, range);
    }
    let request = builder.body(Body::empty()).expect("the request builds");
    let response = router
        .clone()
        .oneshot(request)
        .await
        .expect("the request runs");
    let status = response.status();
    let headers = response.headers().clone();
    let body = to_bytes(response.into_body(), 16 * 1024 * 1024)
        .await
        .expect("the body reads");
    (status, headers, body.to_vec())
}

/// The path-and-query our router must serve for an absolute
/// `https://example.com/...` URL from the manifest.
fn local_url(absolute: &str) -> String {
    let rest = absolute
        .strip_prefix("https://example.com")
        .expect("a manifest URL under our public URL");
    rest.to_string()
}

/// The four-character types of the top-level MP4 boxes of `bytes`.
fn top_level_boxes(bytes: &[u8]) -> Vec<String> {
    let mut boxes = Vec::new();
    let mut offset = 0usize;
    while offset + 8 <= bytes.len() {
        let mut size = u64::from(u32::from_be_bytes(
            bytes[offset..offset + 4].try_into().expect("4 bytes"),
        ));
        if size == 1 {
            if offset + 16 > bytes.len() {
                break;
            }
            size = u64::from_be_bytes(bytes[offset + 8..offset + 16].try_into().expect("8 bytes"));
        }
        if size < 8 || offset as u64 + size > bytes.len() as u64 {
            break;
        }
        let kind = String::from_utf8_lossy(&bytes[offset + 4..offset + 8]).into_owned();
        if kind.chars().all(|c| c.is_ascii_graphic()) {
            boxes.push(kind);
        }
        offset += size as usize;
    }
    boxes
}

/// EBML magic of a WebM init (the EBML header element id).
const WEBM_EBML_HEADER: [u8; 4] = [0x1a, 0x45, 0xdf, 0xa3];
/// Matroska Segment element id (follows the EBML header in an init).
const WEBM_SEGMENT: [u8; 4] = [0x18, 0x53, 0x80, 0x67];
/// Matroska Cluster element id (every WebM media segment starts with one).
const WEBM_CLUSTER: [u8; 4] = [0x1f, 0x43, 0xb6, 0x75];

/// The container an init describes: fMP4 (`ftyp` + `moov`) or WebM (EBML
/// header followed by a Segment). `None`: neither — an invalid init.
fn init_container(init: &[u8]) -> Option<&'static str> {
    let boxes = top_level_boxes(init);
    if boxes.contains(&"ftyp".to_string()) && boxes.contains(&"moov".to_string()) {
        return Some("fmp4");
    }
    if init.starts_with(&WEBM_EBML_HEADER) && init.windows(4).any(|w| w == WEBM_SEGMENT) {
        return Some("webm");
    }
    None
}

/// Whether a media segment is a valid fragment of `container`: fMP4
/// `moof` + `mdat`, or a WebM segment that starts with a Cluster.
fn is_valid_segment(container: &str, bytes: &[u8]) -> bool {
    match container {
        "fmp4" => {
            let boxes = top_level_boxes(bytes);
            boxes.contains(&"moof".to_string()) && boxes.contains(&"mdat".to_string())
        }
        "webm" => bytes.starts_with(&WEBM_CLUSTER),
        _ => false,
    }
}

/// One Representation of the MPD: its type (video/audio) and URLs.
struct Representation {
    content_type: String,
    init_url: String,
    segment_urls: Vec<String>,
}

/// Parse the MPD into Representations (in document order).
fn parse_representations(mpd: &str) -> Vec<Representation> {
    let document = roxmltree::Document::parse(mpd).expect("the MPD is well-formed XML");
    let mut out = Vec::new();
    for set in document
        .descendants()
        .filter(|n| n.has_tag_name("AdaptationSet"))
    {
        let content_type = set.attribute("contentType").unwrap_or("").to_string();
        for rep in set.children().filter(|n| n.has_tag_name("Representation")) {
            let list = rep
                .children()
                .find(|n| n.has_tag_name("SegmentList"))
                .expect("a Representation with segments has a SegmentList");
            let init_url = list
                .children()
                .find(|n| n.has_tag_name("Initialization"))
                .and_then(|n| n.attribute("sourceURL"))
                .expect("a SegmentList names its init")
                .to_string();
            let segment_urls = list
                .children()
                .filter(|n| n.has_tag_name("SegmentURL"))
                .map(|n| {
                    n.attribute("media")
                        .expect("a SegmentURL has media")
                        .to_string()
                })
                .collect();
            out.push(Representation {
                content_type: content_type.clone(),
                init_url,
                segment_urls,
            });
        }
    }
    out
}

#[tokio::test]
#[ignore = "requires network + rustypipe-botguard (RENARD_BOTGUARD_BIN; RENARD_SABR_PLAYER_CLIENT=mweb|desktop, default mweb) and an egress IP googlevideo accepts; passes for both web clients (live 2026-12-06, MacBook). Without botguard (IOS) YouTube now usually returns no SABR url at all."]
async fn net_sabr_http_end_to_end() {
    let state = state();
    let router = api::router(state.clone());
    let dash_path = format!("/x/dash/{VIDEO_ID}.mpd");

    // The manifest, through the real route, at most twice: a cold
    // player-response fetch plus session setup can exceed the first
    // request's wait budget, and YouTube's video and audio init pushes
    // can straddle it (measured 2026-12-02). A refetch rides the same
    // warm session; an MPD still missing a track kind fails below.
    let mut attempts = 0usize;
    let mut plain_responses = 0usize;
    let (mpd, representations) = loop {
        attempts += 1;
        let mpd_text = {
            let (status, _, body) = send(&router, Method::GET, &dash_path, None).await;
            if status != StatusCode::OK {
                println!("  first manifest attempt: {status}, retrying");
                let (status, _, body) = send(&router, Method::GET, &dash_path, None).await;
                assert_eq!(status, StatusCode::OK, "the /x/dash route serves");
                body
            } else {
                body
            }
        };
        let mpd = String::from_utf8(mpd_text).expect("the MPD is UTF-8");
        // A plain-DASH MPD (SegmentBase) means this player response had
        // no `serverAbrStreamingUrl` (Piped-compatible behaviour embeds
        // the signed stream URLs there by design, so it also trips the
        // leak check below). Refetch the player response up to
        // MAX_PLAIN_RESPONSE_ATTEMPTS times, then fail the run.
        if mpd.contains("<SegmentBase") {
            plain_responses += 1;
            if plain_responses >= MAX_PLAIN_RESPONSE_ATTEMPTS {
                panic!(
                    "player response had no SABR url (YouTube variance): \
                     {plain_responses} player fetches in a row served \
                     plain adaptive URLs"
                );
            }
            println!(
                "  player response was plain (no SABR url), {plain_responses}/\
                 {MAX_PLAIN_RESPONSE_ATTEMPTS}; waiting {} s and refetching",
                REFETCH_WAIT_SECS
            );
            tokio::time::sleep(std::time::Duration::from_secs(REFETCH_WAIT_SECS)).await;
            continue;
        }
        for marker in [
            "ustreamer",
            "googlevideo",
            "sabr.",
            "youtube.com",
            "playback",
        ] {
            if let Some(found) = mpd.to_lowercase().find(marker) {
                let start = found.saturating_sub(60);
                let end = (found + marker.len() + 60).min(mpd.len());
                panic!(
                    "the MPD leaks {marker:?} near: {}",
                    mpd[start..end].replace('\n', " ")
                );
            }
        }
        let representations = parse_representations(&mpd);
        println!(
            "MPD reps (attempt {attempts}): {:?}",
            representations
                .iter()
                .map(|r| (r.content_type.as_str(), r.segment_urls.len()))
                .collect::<Vec<_>>()
        );
        let complete = representations.iter().any(|r| r.content_type == "video")
            && representations.iter().any(|r| r.content_type == "audio");
        if complete || attempts >= MAX_MANIFEST_ATTEMPTS {
            break (mpd, representations);
        }
        println!(
            "  MPD lacks video or audio; waiting {} s and refetching",
            REFETCH_WAIT_SECS
        );
        tokio::time::sleep(std::time::Duration::from_secs(REFETCH_WAIT_SECS)).await;
    };
    // Stream-state snapshot behind the manifest (diagnostics for a
    // missing Representation): find the sid in the embedded URLs and ask
    // the table for the formats the stream actually describes.
    if let Some(pos) = mpd.find("/proxy/sabr/") {
        let rest = &mpd[pos + "/proxy/sabr/".len()..];
        let sid = rest.split('/').next().unwrap_or_default();
        // An unauthenticated oneshot request is bucketed as `unknown`.
        if let Some(source) = state.sabr.stream_for(sid, "anon-unknown") {
            for format in source.formats() {
                let init_info = format.init_segment.as_ref().map_or_else(
                    || "no init".to_string(),
                    |init| {
                        format!(
                            "{}B boxes {:?} head {:02x?}",
                            init.len(),
                            top_level_boxes(init),
                            &init[..init.len().min(16)]
                        )
                    },
                );
                println!(
                    "  fmt {}: init={} rows={} mime={:?} first={:?} [{}]",
                    format.key.itag,
                    format.has_init,
                    format.timeline.len(),
                    format.mime_type,
                    format.timeline.first(),
                    init_info,
                );
            }
        } else {
            println!("  stream_for(sid) found nothing");
        }
    }
    let video = representations
        .iter()
        .find(|r| r.content_type == "video")
        .expect("the MPD has a video Representation");
    let audio = representations
        .iter()
        .find(|r| r.content_type == "audio")
        .expect("the MPD has an audio Representation");
    println!(
        "MPD: {} bytes; video {} segments, audio {} segments (pre-manifest timeline)",
        mpd.len(),
        video.segment_urls.len(),
        audio.segment_urls.len(),
    );
    assert!(
        video.segment_urls.len() >= SEGMENTS_PER_FORMAT + SEEK_MARGIN
            && audio.segment_urls.len() >= SEGMENTS_PER_FORMAT,
        "the timeline must cover several segments per format up front"
    );

    // Every first three segments and both inits, through the signed
    // URLs exactly as embedded, are served and are valid fMP4 or WebM
    // (YouTube picks the container per session; MWEB chose WebM 243/251
    // on 2026-12-06). The segments must match their init's container.
    let mut video_container = "";
    for rep in &representations {
        let (status, _, init) = send(&router, Method::GET, &local_url(&rep.init_url), None).await;
        assert_eq!(
            status,
            StatusCode::OK,
            "init served ({} side)",
            rep.content_type
        );
        let container = init_container(&init).unwrap_or_else(|| {
            panic!(
                "{} init is neither fMP4 (ftyp + moov) nor WebM (EBML + Segment): boxes {:?}, head {:02x?}",
                rep.content_type,
                top_level_boxes(&init),
                &init[..init.len().min(8)]
            )
        });
        // The container of the Representation the seek below uses (the
        // MPD lists several video containers since sabr-ladder-1).
        if rep.init_url == video.init_url {
            video_container = container;
        }
        println!(
            "{} init served: {} bytes, {container}",
            rep.content_type,
            init.len()
        );
        for url in rep.segment_urls.iter().take(SEGMENTS_PER_FORMAT) {
            let (status, _, bytes) = send(&router, Method::GET, &local_url(url), None).await;
            assert_eq!(
                status,
                StatusCode::OK,
                "segment served ({} side)",
                rep.content_type
            );
            assert!(
                is_valid_segment(container, &bytes),
                "{} segment is a valid {container} fragment: boxes {:?}, head {:02x?}",
                rep.content_type,
                top_level_boxes(&bytes),
                &bytes[..bytes.len().min(8)]
            );
        }
        println!(
            "{}: {SEGMENTS_PER_FORMAT} segments served as valid fragments",
            rep.content_type
        );
    }

    // A Range request against the first video segment: 206, correct
    // Content-Range, and the bytes are the segment's real prefix.
    let first_video = local_url(&video.segment_urls[0]);
    let (_, _, full) = send(&router, Method::GET, &first_video, None).await;
    let (status, headers, partial) = send(
        &router,
        Method::GET,
        &first_video,
        Some(&format!("bytes=0-{}", RANGE_PREFIX_BYTES - 1)),
    )
    .await;
    assert_eq!(status, StatusCode::PARTIAL_CONTENT, "Range yields 206");
    let total = full.len();
    let want_end = (RANGE_PREFIX_BYTES as usize).min(total) - 1;
    let want = format!("bytes 0-{want_end}/{total}");
    assert_eq!(
        headers
            .get(header::CONTENT_RANGE)
            .and_then(|v| v.to_str().ok()),
        Some(want.as_str()),
        "Content-Range matches the fetched total"
    );
    assert_eq!(
        partial.as_slice(),
        &full[..want_end + 1],
        "the prefix bytes match"
    );
    println!("Range request: 206, {} of {total} bytes", partial.len());

    // A seek: the segment far into the video (a manifest row past the
    // session's current delivery point) through the same signed route.
    let seek_url = &video.segment_urls[video.segment_urls.len() - SEEK_MARGIN - 1];
    let started = std::time::Instant::now();
    let (status, _, bytes) = send(&router, Method::GET, &local_url(seek_url), None).await;
    let elapsed = started.elapsed();
    assert_eq!(
        status,
        StatusCode::OK,
        "the far segment serves after a seek ({elapsed:?})"
    );
    assert!(
        is_valid_segment(video_container, &bytes),
        "the sought segment is a valid {video_container} fragment: head {:02x?}",
        &bytes[..bytes.len().min(8)]
    );
    println!(
        "seek served in {elapsed:?}: {} bytes ({video_container})",
        bytes.len()
    );

    println!(
        "ANSWER: the SABR HTTP layer serves manifest + init + segments + range + seek end to end."
    );
}

#[test]
fn local_url_strips_our_public_host() {
    assert_eq!(
        local_url("https://example.com/proxy/sabr/sid/137_5/7?expire=1&qhash=2"),
        "/proxy/sabr/sid/137_5/7?expire=1&qhash=2"
    );
}
