//! Unit tests for the SABR serving state: sid binding, sid reuse, the
//! idle sweep and the table limits (all through the fake-source seam).

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use bytes::Bytes;
use tokio::time::Instant;

use sabr::FormatDescription;
use sabr::FormatId;
use sabr::FormatKey;
use sabr::StreamError;
use sabr::TableLimits;
use sabr::TimelineEntry;

use super::*;

/// The sentinel the fake answers with; tests assert it reaches callers
/// and never leaks into errors.
const FAKE_BYTES: &[u8] = b"FAKESEG";

/// A stream source that answers from memory and counts its requests.
struct FakeSource {
    formats: Vec<FormatDescription>,
    last_seen: Instant,
    requests: AtomicUsize,
    fail: Mutex<Option<StreamError>>,
    ended: std::sync::atomic::AtomicBool,
}

impl FakeSource {
    fn new() -> Arc<Self> {
        let timeline = vec![TimelineEntry {
            sequence: 0,
            start_ms: 0,
            duration_ms: 5_000,
            byte_len: None,
        }];
        Arc::new(Self {
            formats: vec![FormatDescription {
                key: FormatKey {
                    itag: 137,
                    last_modified: 1_700,
                },
                xtags: String::new(),
                mime_type: Some("video/mp4".to_string()),
                bitrate_bps: Some(4_000_000),
                has_init: true,
                init_segment: Some(Bytes::from_static(FAKE_BYTES)),
                timeline,
            }],
            last_seen: Instant::now(),
            requests: AtomicUsize::new(0),
            fail: Mutex::new(None),
            ended: std::sync::atomic::AtomicBool::new(false),
        })
    }

    /// Marks the fake's session as ended (YouTube refused it).
    fn end(&self) {
        self.ended.store(true, Ordering::Relaxed);
    }

    fn set_fail(&self, error: StreamError) {
        if let Ok(mut fail) = self.fail.lock() {
            *fail = Some(error);
        }
    }

    fn requests(&self) -> usize {
        self.requests.load(Ordering::Relaxed)
    }
}

impl SabrSegmentSource for FakeSource {
    fn get_init(
        &self,
        _format: &FormatId,
    ) -> Pin<Box<dyn Future<Output = Result<Bytes, StreamError>> + Send + '_>> {
        self.requests.fetch_add(1, Ordering::Relaxed);
        let error = self.fail.lock().ok().and_then(|fail| fail.clone());
        Box::pin(async move {
            match error {
                Some(error) => Err(error),
                None => Ok(Bytes::from_static(FAKE_BYTES)),
            }
        })
    }

    fn get_segment(
        &self,
        _format: &FormatId,
        _sequence: i64,
    ) -> Pin<Box<dyn Future<Output = Result<Bytes, StreamError>> + Send + '_>> {
        self.requests.fetch_add(1, Ordering::Relaxed);
        let error = self.fail.lock().ok().and_then(|fail| fail.clone());
        Box::pin(async move {
            match error {
                Some(error) => Err(error),
                None => Ok(Bytes::from_static(FAKE_BYTES)),
            }
        })
    }

    fn formats(&self) -> Vec<FormatDescription> {
        self.formats.clone()
    }

    fn is_idle(&self, idle_timeout: Duration, now: Instant) -> bool {
        self.last_seen
            .checked_add(idle_timeout)
            .is_none_or(|due| now >= due)
    }

    fn readiness(&self) -> StreamReadiness {
        if self.ended.load(Ordering::Relaxed) {
            StreamReadiness::Ended
        } else {
            StreamReadiness::Answered
        }
    }
}

/// A segment answer's `Content-Type` comes from the format the stream
/// described; an unknown format has none.
#[test]
fn mime_type_names_the_described_format_only() {
    let source = FakeSource::new();
    let known = FormatKey {
        itag: 137,
        last_modified: 1_700,
    };
    let unknown = FormatKey {
        itag: 140,
        last_modified: 1_700,
    };
    assert_eq!(
        source.mime_type(&known).as_deref(),
        Some("video/mp4"),
        "the described format"
    );
    assert_eq!(source.mime_type(&unknown), None, "no such format");
}

/// fix-sabr-ended: a session that ended is never handed out again (the
/// open then replaces it in the table), while a live one is shared.
#[test]
fn an_ended_session_is_not_reused() {
    let serve = serve();
    let source = FakeSource::new();
    let sid = serve.register_fake("u1".to_string(), &video_id(), source.clone());
    let key = SabrKey {
        owner: "u1".to_string(),
        video_id: video_id().as_str().to_string(),
    };
    let open = serve.reused(&key).expect("a live session is reused");
    assert_eq!(open.sid, sid);
    source.end();
    assert!(serve.reused(&key).is_none(), "an ended one is not");
}

fn serve() -> SabrServe {
    SabrServe::new(
        TableLimits {
            max_streams_total: 4,
            max_streams_per_user: 2,
            max_guest_streams: 4,
            idle_timeout: Duration::from_secs(10),
        },
        false,
        extractor::SabrPlayerClient::Ios,
    )
}

fn video_id() -> VideoId {
    VideoId::try_new("aaaaaaaaaaa").expect("a valid id")
}

#[test]
fn sid_is_bound_to_its_owner() {
    let serve = serve();
    let sid = serve.register_fake("u1".to_string(), &video_id(), FakeSource::new());
    assert!(!sid.is_empty(), "a sid is handed out");
    assert!(
        serve.stream_for(&sid, "u1").is_some(),
        "the owner it was opened for can use it"
    );
    assert!(
        serve.stream_for(&sid, "u2").is_none(),
        "another owner gets the same answer as for an unknown sid"
    );
    assert!(
        serve.stream_for("ffffffff", "u1").is_none(),
        "an unknown sid is refused"
    );
}

#[test]
fn repeated_opens_of_one_key_share_a_sid() {
    let serve = serve();
    let first = serve.register_fake("u1".to_string(), &video_id(), FakeSource::new());
    let second = serve.register_fake("u1".to_string(), &video_id(), FakeSource::new());
    assert_eq!(first, second, "the live sid is reused, not re-minted");
    let other = serve.register_fake("u2".to_string(), &video_id(), FakeSource::new());
    assert_ne!(first, other, "a different owner gets its own sid");
}

#[test]
fn sweep_drops_idle_sources_and_their_sids() {
    let serve = serve();
    let sid = serve.register_fake("u1".to_string(), &video_id(), FakeSource::new());
    let now = Instant::now();
    assert_eq!(serve.sweep(now), 0, "nothing is idle yet");
    assert!(
        serve.stream_for(&sid, "u1").is_some(),
        "a live sid survives the sweep"
    );
    let later = now
        .checked_add(Duration::from_secs(11))
        .expect("the clock can advance");
    serve.sweep(later);
    assert!(
        serve.stream_for(&sid, "u1").is_none(),
        "an expired source's sid stops resolving"
    );
    let fresh = serve.register_fake("u1".to_string(), &video_id(), FakeSource::new());
    assert_ne!(sid, fresh, "after the sweep a new open mints a new sid");
}

#[test]
fn fake_error_is_returned_to_the_caller() {
    let serve = serve();
    let source = FakeSource::new();
    source.set_fail(StreamError::Timeout);
    let sid = serve.register_fake("u1".to_string(), &video_id(), source.clone());
    let stream = serve
        .stream_for(&sid, "u1")
        .expect("the sid resolves to the fake source");
    let format = FormatId {
        itag: 137,
        last_modified: 1_700,
        xtags: String::new(),
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .expect("a runtime to poll the fake");
    let error = runtime
        .block_on(stream.get_segment(&format, 0))
        .expect_err("the configured failure surfaces");
    assert!(matches!(error, StreamError::Timeout));
    assert_eq!(source.requests(), 1, "the fake saw the request");
}

/// A streams payload with SABR inputs and one token (yt-sabr-4a).
fn streams_with_token(token: Option<&str>) -> Streams {
    let mut streams = Streams {
        server_abr_streaming_url: Some("https://sabr.invalid/signed?sqtm=1".to_string()),
        video_playback_ustreamer_config: Some("cfg".to_string()),
        video_streams: vec![PipedStream {
            mime_type: Some("video/mp4".into()),
            codec: Some("av01.0.08M.08".into()),
            video_only: true,
            itag: 137,
            bitrate: 4_000_000,
            url: Some("https://video.invalid/init?sqtm=xyz".to_string()),
            init_start: 0,
            init_end: 999,
            ..Default::default()
        }],
        ..Streams::default()
    };
    streams.po_token = token.map(model::streams::PoToken::new);
    streams
}

/// The content PO token travels from the payload into the SABR session
/// input (and from there into every streamerContext), and a payload
/// without one keeps the old no-token input.
#[test]
fn po_token_flows_into_the_sabr_start_input() {
    let input = sabr_input_from_streams(
        &streams_with_token(Some("FAKETOKEN-vid")),
        extractor::SabrPlayerClient::Mweb,
    )
    .expect("SABR inputs present");
    assert_eq!(input.po_token.as_deref(), Some("FAKETOKEN-vid".as_bytes()));
    assert_eq!(
        input.identity.user_agent(),
        extractor::sabr_client_identity(extractor::SabrPlayerClient::Mweb).user_agent,
        "the session identity follows the SABR player client"
    );

    let none = sabr_input_from_streams(&streams_with_token(None), extractor::SabrPlayerClient::Ios)
        .expect("SABR inputs present");
    assert_eq!(none.po_token, None, "no token, no input change");
}

/// With a token, every init-segment fallback URL carries it as `pot=`
/// (percent-encoded, appended `?`/`&`-aware); without one, the URLs are
/// untouched (yt-sabr-4a).
#[test]
fn init_fallback_urls_carry_the_pot_parameter() {
    let with_token = init_fallbacks(&streams_with_token(Some("a b+c")));
    let url = &with_token.values().next().expect("one fallback").url;
    assert!(
        url.starts_with("https://video.invalid/init?sqtm=xyz&"),
        "{url}"
    );
    assert!(
        url.contains("pot=a%20b%2Bc"),
        "token must be encoded: {url}"
    );
    assert!(!url.contains("a b"), "raw token bytes must not leak: {url}");

    let plain = init_fallbacks(&streams_with_token(None));
    assert_eq!(
        plain.values().next().expect("one fallback").url,
        "https://video.invalid/init?sqtm=xyz"
    );
}

/// A URL without a query gets `?pot=` instead of `&pot=`.
#[test]
fn pot_parameter_uses_the_right_separator() {
    let mut streams = streams_with_token(Some("t"));
    streams.video_streams[0].url = Some("https://video.invalid/init".to_string());
    let fallbacks = init_fallbacks(&streams);
    assert_eq!(
        fallbacks.values().next().expect("one fallback").url,
        "https://video.invalid/init?pot=t"
    );
}

/// A 4K ladder with three codecs (AV1, VP9, AVC) has more formats than
/// the cap: every height keeps at least one format, the extra codecs go.
#[test]
fn the_requested_ladder_keeps_every_height_over_the_cap() {
    let heights = [144, 240, 360, 480, 720, 1080, 1440, 2160];
    let mut video = Vec::new();
    let mut itag = 100;
    for (codec, scale) in [("av01", 3), ("vp9", 2), ("avc1", 1)] {
        for height in heights {
            if codec == "avc1" && height > 1080 {
                continue;
            }
            itag += 1;
            video.push(PipedStream {
                itag,
                video_only: true,
                height,
                bitrate: height * 1000 * scale,
                codec: Some(codec.to_string()),
                ..Default::default()
            });
        }
    }
    assert!(video.len() > SABR_MAX_REQUESTED_VIDEO_FORMATS);
    let picked = requested_streams(&video, SABR_MAX_REQUESTED_VIDEO_FORMATS);
    assert_eq!(picked.len(), SABR_MAX_REQUESTED_VIDEO_FORMATS);
    for height in heights {
        assert!(
            picked.iter().any(|stream| stream.height == height),
            "height {height} must stay in the request"
        );
    }
    let bitrates: Vec<i32> = picked.iter().map(|stream| stream.bitrate).collect();
    let mut sorted = bitrates.clone();
    sorted.sort_by(|a, b| b.cmp(a));
    assert_eq!(
        bitrates, sorted,
        "the request order stays highest bitrate first"
    );
    // Under the cap nothing is dropped.
    let few = &video[..4];
    assert_eq!(
        requested_streams(few, SABR_MAX_REQUESTED_VIDEO_FORMATS).len(),
        4
    );
}

#[test]
fn sabr_audio_requests_only_the_original_track_when_dubs_exist() {
    let track = |itag: i32, kind: Option<&str>| PipedStream {
        itag,
        audio_track_type: kind.map(str::to_string),
        ..PipedStream::default()
    };
    let streams = vec![
        track(141, Some("DUBBED")),
        track(140, Some("ORIGINAL")),
        track(251, Some("original")),
        track(250, Some("DUBBED")),
    ];
    let itags: Vec<i32> = original_audio(&streams).iter().map(|s| s.itag).collect();
    assert_eq!(itags, vec![140, 251]);
    let untyped = vec![track(140, None), track(141, Some("DUBBED"))];
    let itags: Vec<i32> = original_audio(&untyped).iter().map(|s| s.itag).collect();
    assert_eq!(itags, vec![140], "no track type counts as the original");
    let only_dubs = vec![track(141, Some("DUBBED"))];
    assert_eq!(
        original_audio(&only_dubs).len(),
        1,
        "never left with nothing"
    );
}

/// A dubbed track shares the original's itag: the init fallback of that
/// itag must point at the original's file, the one the session asks for.
#[test]
fn init_fallbacks_keep_the_original_audio_track() {
    let track = |kind: &str, url: &str| PipedStream {
        itag: 251,
        url: Some(url.to_owned()),
        bitrate: 128_000,
        audio_track_type: Some(kind.to_owned()),
        ..PipedStream::default()
    };
    let streams = Streams {
        audio_streams: vec![
            track("ORIGINAL", "https://video.invalid/original"),
            track("DUBBED", "https://video.invalid/dub"),
        ],
        ..Streams::default()
    };
    let fallbacks = init_fallbacks(&streams);
    assert_eq!(
        fallbacks.get(&251).map(|fallback| fallback.url.as_str()),
        Some("https://video.invalid/original"),
        "the dub must not replace the original's fallback"
    );
}

#[test]
fn sabr_names_the_original_track_when_dubs_exist() {
    let track = |kind: Option<&str>, id: Option<&str>| PipedStream {
        itag: 251,
        audio_track_type: kind.map(str::to_string),
        audio_track_id: id.map(str::to_string),
        ..PipedStream::default()
    };
    let dubbed = vec![
        track(Some("DUBBED"), Some("bn.10")),
        track(Some("ORIGINAL"), Some("en-US.4")),
        track(Some("DUBBED"), Some("fr-FR.10")),
    ];
    assert_eq!(original_track_id(&dubbed), "en-US.4");
    let single = vec![track(Some("ORIGINAL"), Some("en-US.4"))];
    assert_eq!(
        original_track_id(&single),
        "",
        "one track: nothing to choose"
    );
    let untyped = vec![track(None, None)];
    assert_eq!(original_track_id(&untyped), "");
}

#[test]
fn a_stream_end_is_logged_once() {
    use std::sync::atomic::AtomicBool;
    let logged = AtomicBool::new(false);
    let failed = StreamError::SessionFailed(sabr::SabrSessionError::Stalled);
    assert_eq!(
        stream_end_line(&logged, "dQw4w9WgXcQ", &StreamError::NotFound),
        None,
        "a missing segment is not an end"
    );
    assert_eq!(
        stream_end_line(&logged, "dQw4w9WgXcQ", &failed).as_deref(),
        Some(
            "sabr: the stream for dQw4w9WgXcQ ended (session:stalled); \
             its later segments answer 502"
        ),
        "the first failure is logged"
    );
    assert_eq!(
        stream_end_line(&logged, "dQw4w9WgXcQ", &failed),
        None,
        "every later failure of the same stream is not"
    );
}

/// decisions-d: guest buckets count toward the table's guest share,
/// signed-in owners do not.
#[test]
fn guest_owners_are_guest_keys() {
    use sabr::SabrStreamKey;
    let key = |owner: &str| SabrKey {
        owner: owner.to_owned(),
        video_id: "dQw4w9WgXcQ".to_owned(),
    };
    assert!(key(&format!("{ANON_OWNER_PREFIX}192/0/2/24")).is_guest());
    assert!(!key("u00000000-0000-0000-0000-000000000001").is_guest());
}
