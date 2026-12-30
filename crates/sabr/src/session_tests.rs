//! Unit tests for the session driver. All fixtures use fake hosts and
//! fake credentials; the scripted transport replays canned UMP byte
//! streams so no network is ever touched.

use std::collections::VecDeque;
use std::sync::Arc;

use bytes::Bytes;

use crate::messages::{DecodedPart, ProtectionState, StreamerContext, classify, wire};
use crate::proto::{Reader, Value, Writer, varint_to_i64};
use crate::transport::{TransportError, TransportResponse};

use super::*;

// ── The scripted transport ───────────────────────────────────────────

/// One canned answer to one request.
pub(crate) struct ScriptResponse {
    content_type: Option<String>,
    /// Body chunks, in order; the stream ends after the last one.
    chunks: Vec<Vec<u8>>,
    /// If set, this request fails with a transport error of this kind.
    fail: Option<&'static str>,
    /// If set, the body never produces a chunk (a stalled connection).
    endless: bool,
    /// If set, each chunk after the first arrives this long after the
    /// previous one (a response still downloading).
    pace: Option<std::time::Duration>,
    /// If set, the response headers never arrive (YouTube holding a
    /// request without answering).
    held: bool,
}

impl ScriptResponse {
    pub(crate) fn ump(chunks: Vec<Vec<u8>>) -> Self {
        Self {
            content_type: Some("application/vnd.yt-ump".to_string()),
            chunks,
            fail: None,
            endless: false,
            pace: None,
            held: false,
        }
    }

    pub(crate) fn endless() -> Self {
        Self {
            content_type: Some("application/vnd.yt-ump".to_string()),
            chunks: Vec::new(),
            fail: None,
            endless: true,
            pace: None,
            held: false,
        }
    }

    /// Streams `chunks`, then holds the body open forever: the driver
    /// delivers the parts and keeps the connection — its next request
    /// happens only when a steer (seek) or a close interrupts the read.
    /// Like [`Self::ump_open`], with `pace` between chunks.
    pub(crate) fn ump_paced_open(chunks: Vec<Vec<u8>>, pace: std::time::Duration) -> Self {
        Self {
            pace: Some(pace),
            ..Self::ump_open(chunks)
        }
    }

    /// A request that fails at the transport level with `kind`.
    pub(crate) fn failed(kind: &'static str) -> Self {
        Self {
            fail: Some(kind),
            ..Self::ump(Vec::new())
        }
    }

    /// A request whose headers never arrive; only a steer ends the wait.
    pub(crate) fn held() -> Self {
        Self {
            held: true,
            ..Self::endless()
        }
    }

    pub(crate) fn ump_open(chunks: Vec<Vec<u8>>) -> Self {
        Self {
            content_type: Some("application/vnd.yt-ump".to_string()),
            chunks,
            fail: None,
            endless: true,
            pace: None,
            held: false,
        }
    }
}

/// Everything the driver sent in one request, as observed by the fake.
pub(crate) struct RecordedRequest {
    pub(crate) url: String,
    pub(crate) query: SabrQuery,
    pub(crate) body: Vec<u8>,
    pub(crate) at: tokio::time::Instant,
}

/// A transport that answers from a script; once the script is exhausted
/// every further request fails, which is how tests end the session.
pub(crate) struct ScriptedTransport {
    responses: std::sync::Mutex<VecDeque<ScriptResponse>>,
    requests: Arc<std::sync::Mutex<Vec<RecordedRequest>>>,
}

impl ScriptedTransport {
    pub(crate) fn new(responses: Vec<ScriptResponse>) -> Self {
        Self {
            responses: std::sync::Mutex::new(responses.into()),
            requests: Arc::new(std::sync::Mutex::new(Vec::new())),
        }
    }

    pub(crate) fn requests(&self) -> Arc<std::sync::Mutex<Vec<RecordedRequest>>> {
        Arc::clone(&self.requests)
    }
}

impl SabrTransport for ScriptedTransport {
    async fn post(
        &self,
        url: String,
        query: &SabrQuery,
        body: Vec<u8>,
    ) -> Result<TransportResponse, TransportError> {
        {
            let mut requests = self.requests.lock().expect("test lock");
            requests.push(RecordedRequest {
                url,
                query: query.clone(),
                body,
                at: tokio::time::Instant::now(),
            });
        }
        let next = self.responses.lock().expect("test lock").pop_front();
        match next {
            None => Err(TransportError::new(
                "script-exhausted",
                &"no scripted response is left",
            )),
            Some(script) => {
                if let Some(kind) = script.fail {
                    return Err(TransportError::new(kind, &"scripted transport failure"));
                }
                if script.held {
                    std::future::pending::<()>().await;
                }
                let chunks: Vec<Result<Bytes, TransportError>> = script
                    .chunks
                    .into_iter()
                    .map(|chunk| Ok(Bytes::from(chunk)))
                    .collect();
                let pace = script.pace;
                let chunks: Box<
                    dyn futures_util::Stream<Item = Result<Bytes, TransportError>> + Send + Unpin,
                > = match pace {
                    None => Box::new(futures_util::stream::iter(chunks)),
                    Some(pace) => Box::new(Box::pin(
                        futures_util::stream::iter(chunks.into_iter().enumerate()).then(
                            move |(index, chunk)| async move {
                                if index > 0 {
                                    tokio::time::sleep(pace).await;
                                }
                                chunk
                            },
                        ),
                    )),
                };
                let body: crate::transport::ChunkStream<'static> =
                    if script.endless {
                        // Emit every chunk, then never finish: an open body.
                        Box::pin(chunks.chain(futures_util::stream::pending::<
                            Result<Bytes, TransportError>,
                        >()))
                    } else {
                        Box::pin(chunks)
                    };
                Ok(TransportResponse {
                    status: 200,
                    content_type: script.content_type,
                    body,
                })
            }
        }
    }
}

// ── UMP fixture builders (fake hosts and payloads) ───────────────────

pub(crate) fn ump_part(part_type: u32, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    crate::ump::write_compact_int(u64::from(part_type), &mut out).expect("fits");
    crate::ump::write_compact_int(payload.len() as u64, &mut out).expect("fits");
    out.extend_from_slice(payload);
    out
}

/// A `MEDIA_HEADER` part payload. Field numbers follow the verified table
/// in `docs/inventory/sabr-wire.md` (the same numbers `messages.rs` reads).
fn media_header_payload(
    header_id: u64,
    itag: i32,
    last_modified: u64,
    is_init: bool,
    sequence: i32,
    start_ms: i64,
    duration_ms: i64,
) -> Vec<u8> {
    let mut w = Writer::new();
    w.put_varint(1, header_id); // headerId
    w.put_string(2, "dQw4w9WgXcQ"); // videoId (a well-known id, not a secret)
    w.put_int32(3, itag); // itag
    w.put_varint(4, last_modified); // lastModified
    w.put_bool(8, is_init); // isInitializationSegment
    w.put_int32(9, sequence); // sequenceNumber
    w.put_int64(11, start_ms); // startMs
    w.put_int64(12, duration_ms); // durationMs
    w.into_bytes()
}

pub(crate) fn media_header_part(
    header_id: u64,
    itag: i32,
    is_init: bool,
    sequence: i32,
    start_ms: i64,
    duration_ms: i64,
) -> Vec<u8> {
    media_header_part_lmt(
        header_id,
        itag,
        MEDIA_LAST_MODIFIED,
        is_init,
        sequence,
        start_ms,
        duration_ms,
    )
}

/// Like [`media_header_part`], with an explicit wire `lastModified`
/// (0 = "the format has none", matching `SabrFormat::last_modified:
/// None`).
pub(crate) fn media_header_part_lmt(
    header_id: u64,
    itag: i32,
    last_modified: u64,
    is_init: bool,
    sequence: i32,
    start_ms: i64,
    duration_ms: i64,
) -> Vec<u8> {
    ump_part(
        crate::ump::part_type::MEDIA_HEADER,
        &media_header_payload(
            header_id,
            itag,
            last_modified,
            is_init,
            sequence,
            start_ms,
            duration_ms,
        ),
    )
}

pub(crate) fn media_part(header_id: u8, bytes: &[u8]) -> Vec<u8> {
    let mut payload = vec![header_id];
    payload.extend_from_slice(bytes);
    ump_part(crate::ump::part_type::MEDIA, &payload)
}

pub(crate) fn media_end_part() -> Vec<u8> {
    ump_part(crate::ump::part_type::MEDIA_END, &[])
}

pub(crate) fn policy_part(backoff_ms: i64, cookie: &[u8]) -> Vec<u8> {
    let mut w = Writer::new();
    w.put_int64(4, backoff_ms); // backoffMs
    if !cookie.is_empty() {
        w.put_bytes(7, cookie); // playbackCookie
    }
    ump_part(crate::ump::part_type::NEXT_REQUEST_POLICY, &w.into_bytes())
}

pub(crate) fn protection_part(status: i32, max_retries: i32) -> Vec<u8> {
    let mut w = Writer::new();
    w.put_int32(1, status); // status
    w.put_int32(2, max_retries); // maxRetries
    ump_part(
        crate::ump::part_type::STREAM_PROTECTION_STATUS,
        &w.into_bytes(),
    )
}

pub(crate) fn redirect_part(url: &str) -> Vec<u8> {
    let mut w = Writer::new();
    w.put_string(1, url); // url
    ump_part(crate::ump::part_type::SABR_REDIRECT, &w.into_bytes())
}

/// The `lastModified` every default fixture header carries; `fake_input`
/// selects the video format with this value.
pub(crate) const MEDIA_LAST_MODIFIED: u64 = 1_735_000_000_000;

/// One segment's worth of parts: header, media, end.
pub(crate) fn segment_parts(
    header_id: u8,
    itag: i32,
    data: &[u8],
    start_ms: i64,
    duration_ms: i64,
) -> Vec<u8> {
    segment_parts_lmt(
        header_id,
        itag,
        MEDIA_LAST_MODIFIED,
        data,
        start_ms,
        duration_ms,
    )
}

/// Like [`segment_parts`], with an explicit wire `lastModified`.
pub(crate) fn segment_parts_lmt(
    header_id: u8,
    itag: i32,
    last_modified: u64,
    data: &[u8],
    start_ms: i64,
    duration_ms: i64,
) -> Vec<u8> {
    let mut out = media_header_part_lmt(
        u64::from(header_id),
        itag,
        last_modified,
        false,
        i32::from(header_id),
        start_ms,
        duration_ms,
    );
    out.extend_from_slice(&media_part(header_id, data));
    out.extend_from_slice(&media_end_part());
    out
}

// ── Input builders ───────────────────────────────────────────────────

pub(crate) fn fake_input() -> SabrStartInput {
    SabrStartInput {
        url: "https://sabr.invalid/signed-path-token?init=1".to_string(),
        // Base64url of "fake-config"; a fake, not a credential.
        ustreamer_config: "ZmFrZS1jb25maWc".to_string(),
        video_formats: vec![SabrFormat {
            itag: 137,
            last_modified: Some("1735000000000".to_string()),
            xtags: String::new(),
            width: 1920,
            height: 1080,
            bitrate_bits_per_sec: 4_000_000,
        }],
        audio_formats: vec![SabrFormat {
            itag: 140,
            last_modified: None,
            xtags: String::new(),
            width: 0,
            height: 0,
            bitrate_bits_per_sec: 128_000,
        }],
        identity: test_identity(),
        player_response_context: None,
        po_token: None,
        po_token_source: None,
        audio_track_id: String::new(),
        cpn: None,
        ad_break_scheduled: false,
    }
}

/// An IOS-client identity for tests: mirrors the values of the extractor's
/// IOS client (rustypipe constants) so request-shape tests see realistic
/// identity bytes.
pub(crate) fn test_identity() -> SabrClientIdentity {
    SabrClientIdentity::from_innertube(SabrInnertubeClient {
        client_name: 5,
        client_version: "20.03.02",
        os_name: "iPhone",
        os_version: "18.2.1.22C161",
        device_model: "iPhone16,2",
        user_agent: "com.google.ios.youtube/20.03.02 (iPhone16,2; U; CPU iOS 18_2_1 like Mac OS X)",
    })
}

/// Start a session against a scripted transport; returns the session and
/// the request log so tests can inspect what was sent.
fn start(
    script: Vec<ScriptResponse>,
) -> (SabrSession, Arc<std::sync::Mutex<Vec<RecordedRequest>>>) {
    let transport = ScriptedTransport::new(script);
    let requests = transport.requests();
    let session = SabrSession::start(fake_input(), transport).expect("a valid input starts");
    (session, requests)
}

/// Drain every item the driver produces, ending at the `EndOfStream`
/// sentinel or the queue closing.
async fn drain(session: &mut SabrSession) -> Vec<SabrItem> {
    let mut items = Vec::new();
    while let Some(item) = session.next_item().await {
        let done = matches!(item, SabrItem::EndOfStream);
        items.push(item);
        if done {
            break;
        }
    }
    items
}

fn segments(items: &[SabrItem]) -> Vec<&SabrSegment> {
    items
        .iter()
        .filter_map(|item| match item {
            SabrItem::Segment(segment) => Some(segment),
            _ => None,
        })
        .collect()
}

pub(crate) fn requests(log: &Arc<std::sync::Mutex<Vec<RecordedRequest>>>) -> Vec<RecordedRequest> {
    let mut guard = log.lock().expect("test lock");
    std::mem::take(&mut *guard)
}

/// Read one `int64`-style varint field from an encoded request body.
pub(crate) fn request_int64(body: &[u8], field: u32) -> Option<i64> {
    Reader::new(body).find_map(|entry| match entry {
        Ok((number, Value::Varint(value))) if number == field => Some(varint_to_i64(value)),
        _ => None,
    })
}

// ── Tests ────────────────────────────────────────────────────────────

#[tokio::test]
async fn happy_path_delivers_all_formats_in_wire_order() {
    let mut response = Vec::new();
    response.extend_from_slice(&media_header_part(0, 137, true, 0, 0, 0));
    response.extend_from_slice(&media_part(0, b"INIT"));
    response.extend_from_slice(&media_end_part());
    response.extend_from_slice(&segment_parts(1, 137, b"AAAA", 0, 4000));
    response.extend_from_slice(&segment_parts(2, 140, b"CCCC", 0, 4000));
    response.extend_from_slice(&segment_parts(3, 137, b"BBBB", 4000, 4000));
    let (mut session, _log) = start(vec![ScriptResponse::ump(vec![response])]);

    let items = drain(&mut session).await;
    let segs = segments(&items);
    assert_eq!(segs.len(), 4, "init, video A, audio, video B");
    assert!(
        segs[0].is_initialization,
        "the first segment is the init segment"
    );
    assert_eq!(segs[0].data, Bytes::from_static(b"INIT"));
    assert_eq!(segs[0].format.itag, 137);
    assert_eq!(segs[1].data, Bytes::from_static(b"AAAA"));
    assert!(!segs[1].is_initialization);
    assert_eq!(segs[1].format.itag, 137);
    assert_eq!(segs[2].format.itag, 140, "the audio segment follows");
    assert_eq!(segs[3].data, Bytes::from_static(b"BBBB"), "wire order");
    assert_eq!(segs[3].start_ms, 4000);
    assert_eq!(segs[3].duration_ms, 4000);
    assert_eq!(segs[3].sequence_number, Some(3));
    // Script exhausted: the next request fails and the session ends.
    assert!(matches!(
        session.terminal_error(),
        Some(SabrError::Transport(_))
    ));
}

#[tokio::test]
async fn byte_by_byte_chunks_reassemble_identically() {
    let mut response = Vec::new();
    response.extend_from_slice(&segment_parts(0, 137, b"0123456789abcdef", 0, 4000));
    let whole = ScriptResponse::ump(vec![response.clone()]);
    let tiny = ScriptResponse::ump(response.iter().map(|byte| vec![*byte]).collect());
    let (mut session_a, _) = start(vec![whole]);
    let (mut session_b, _) = start(vec![tiny]);
    let items_a = drain(&mut session_a).await;
    let items_b = drain(&mut session_b).await;
    let segs_a = segments(&items_a);
    let segs_b = segments(&items_b);
    assert_eq!(segs_a.len(), 1);
    assert_eq!(segs_a.len(), segs_b.len(), "framing survives chunk splits");
    assert_eq!(segs_a[0].data, segs_b[0].data, "identical bytes either way");
    assert_eq!(segs_a[0].data, Bytes::from_static(b"0123456789abcdef"));
}

#[tokio::test]
async fn redirect_rotates_the_url_for_the_next_request() {
    let (mut session, log) = start(vec![
        ScriptResponse::ump(vec![redirect_part(
            "https://rotated.invalid/new-path?sig=9",
        )]),
        ScriptResponse::ump(vec![segment_parts(0, 137, b"DATA", 0, 4000)]),
    ]);
    let items = drain(&mut session).await;
    let segs = segments(&items);
    assert_eq!(segs.len(), 1, "the rotated response delivered media");
    let log = requests(&log);
    assert!(log.len() >= 2, "redirect response, then media response");
    assert_eq!(
        log[1].url, "https://rotated.invalid/new-path?init=1",
        "the redirect replaces the path but our query survives"
    );
}

#[tokio::test]
async fn redirect_without_media_hits_the_loop_limit() {
    let mut script = Vec::new();
    for _ in 0..MAX_CONSECUTIVE_REDIRECTS_WITHOUT_MEDIA + 2 {
        script.push(ScriptResponse::ump(vec![redirect_part(
            "https://rotated.invalid/new-path",
        )]));
    }
    let (mut session, log) = start(script);
    let items = drain(&mut session).await;
    assert!(
        segments(&items).is_empty(),
        "a pure redirect loop delivers nothing"
    );
    assert!(
        matches!(session.terminal_error(), Some(SabrError::RedirectLoop)),
        "the loop must terminate with RedirectLoop"
    );
    assert!(
        requests(&log).len() <= MAX_CONSECUTIVE_REDIRECTS_WITHOUT_MEDIA as usize + 2,
        "the driver must stop on its own, not run out the script"
    );
}

#[tokio::test(start_paused = true)]
async fn policy_backoff_is_honoured() {
    let (mut session, log) = start(vec![
        ScriptResponse::ump(vec![policy_part(5_000, b"")]),
        ScriptResponse::ump(vec![segment_parts(0, 137, b"DATA", 0, 4000)]),
    ]);
    // Let the first request happen, then confirm the second one waits.
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }
    let first_at = {
        let guard = log.lock().expect("test lock");
        guard.first().expect("first request sent").at
    };
    tokio::time::advance(std::time::Duration::from_millis(4_900)).await;
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }
    {
        let guard = log.lock().expect("test lock");
        assert_eq!(guard.len(), 1, "the backoff must not be over yet");
    }
    tokio::time::advance(std::time::Duration::from_millis(200)).await;
    let items = drain(&mut session).await;
    assert_eq!(
        segments(&items).len(),
        1,
        "the stream resumes after the backoff"
    );
    let guard = log.lock().expect("test lock");
    let second_at = guard.get(1).expect("second request sent").at;
    assert!(
        second_at - first_at >= std::time::Duration::from_millis(5_000),
        "the second request waited at least the policy backoff"
    );
}

#[tokio::test]
async fn backoff_longer_than_the_limit_terminates() {
    let (mut session, _log) = start(vec![ScriptResponse::ump(vec![policy_part(60_000, b"")])]);
    drain(&mut session).await;
    match session.terminal_error() {
        Some(SabrError::InvalidInput(message)) => {
            assert!(message.contains("backoff"), "the message names the cause");
        }
        other => panic!("expected an invalid-input termination, got {other:?}"),
    }
}

#[tokio::test]
async fn protection_status_terminates_the_session() {
    for (status, expected) in [
        (2, ProtectionState::AttestationPending),
        (3, ProtectionState::Protected),
    ] {
        let (mut session, _log) =
            start(vec![ScriptResponse::ump(vec![protection_part(status, 5)])]);
        drain(&mut session).await;
        match session.terminal_error() {
            Some(SabrError::Protection {
                status: got,
                max_retries,
            }) => {
                assert_eq!(
                    got, status,
                    "status {status} must end the session ({expected})"
                );
                assert_eq!(max_retries, 5);
            }
            other => panic!("expected a protection termination for {expected}, got {other:?}"),
        }
    }
}

#[tokio::test]
async fn unknown_protection_status_passes_through() {
    let mut response = Vec::new();
    response.extend_from_slice(&protection_part(7, 0));
    response.extend_from_slice(&segment_parts(0, 137, b"DATA", 0, 4000));
    let (mut session, _log) = start(vec![ScriptResponse::ump(vec![response])]);
    let items = drain(&mut session).await;
    assert_eq!(
        segments(&items).len(),
        1,
        "an undocumented status must not stop an otherwise working stream"
    );
}

#[tokio::test]
async fn truncated_response_terminates_as_parse_error() {
    let mut response = segment_parts(0, 137, b"0123456789", 0, 4000);
    let cut = response.len() - 5;
    response.truncate(cut); // a media part that never finishes framing
    let (mut session, _log) = start(vec![ScriptResponse::ump(vec![response])]);
    drain(&mut session).await;
    assert!(
        matches!(session.terminal_error(), Some(SabrError::Parse(_))),
        "a body ending mid-frame is a parse failure"
    );
}

#[tokio::test]
async fn wrong_content_type_terminates_immediately() {
    let mut wrong = ScriptResponse::ump(vec![segment_parts(0, 137, b"DATA", 0, 4000)]);
    wrong.content_type = Some("application/json".to_string());
    let (mut session, log) = start(vec![wrong]);
    let items = drain(&mut session).await;
    assert!(segments(&items).is_empty());
    match session.terminal_error() {
        Some(SabrError::WrongContentType(got)) => assert_eq!(got, "application/json"),
        other => panic!("expected a wrong-content-type termination, got {other:?}"),
    }
    assert_eq!(requests(&log).len(), 1, "no retry after a non-UMP answer");
}

#[tokio::test]
async fn ustreamer_content_type_spelling_is_accepted() {
    // Upstream documents the media payload as application/vnd.youtube.yt-ustreamer;
    // a response using that spelling must stream, not terminate.
    let mut alt = ScriptResponse::ump(vec![segment_parts(0, 137, b"DATA", 0, 4000)]);
    alt.content_type = Some("application/vnd.youtube.yt-ustreamer".to_string());
    let (mut session, _log) = start(vec![alt]);
    assert_eq!(segments(&drain(&mut session).await).len(), 1);
    // Script exhausted (not a content-type rejection) ends the session.
    assert!(matches!(
        session.terminal_error(),
        Some(SabrError::Transport(_))
    ));
}

#[tokio::test]
async fn repeated_empty_media_terminates_as_stalled() {
    let mut response = media_header_part(0, 137, false, 0, 0, 4000);
    for _ in 0..MAX_CONSECUTIVE_EMPTY_MEDIA + 2 {
        response.extend_from_slice(&media_part(0, b""));
    }
    let (mut session, _log) = start(vec![ScriptResponse::ump(vec![response])]);
    drain(&mut session).await;
    assert!(
        matches!(session.terminal_error(), Some(SabrError::Stalled)),
        "more than the limit of empty media parts must end the session"
    );
}

#[tokio::test]
async fn rn_increments_and_cpn_is_stable() {
    let (mut session, log) = start(vec![
        ScriptResponse::ump(vec![]),
        ScriptResponse::ump(vec![segment_parts(0, 137, b"D", 0, 1000)]),
    ]);
    drain(&mut session).await;
    let log = requests(&log);
    assert!(log.len() >= 2, "at least the two scripted requests");
    assert_eq!(log[0].query.rn, 0);
    assert_eq!(log[1].query.rn, 1);
    assert_eq!(log[0].query.alr, "yes");
    assert_eq!(
        log[0].query.content_playback_nonce, log[1].query.content_playback_nonce,
        "one nonce per session"
    );
    assert_eq!(
        log[0].query.content_playback_nonce.len(),
        NONCE_LENGTH,
        "the nonce has the standard length"
    );
}

#[tokio::test]
async fn policy_playback_cookie_is_echoed() {
    let (mut session, log) = start(vec![
        ScriptResponse::ump(vec![policy_part(0, b"cookie-bytes")]),
        ScriptResponse::ump(vec![segment_parts(0, 137, b"D", 0, 1000)]),
    ]);
    drain(&mut session).await;
    let log = requests(&log);
    assert!(log.len() >= 2);
    // Decode the second request: the streamer context must carry the
    // server's cookie back out.
    let streamer_context = Reader::new(&log[1].body)
        .find_map(|entry| match entry {
            Ok((wire::request::STREAMER_CONTEXT, Value::LengthDelimited(bytes))) => {
                Some(StreamerContext::from_bytes(bytes).expect("our own request parses"))
            }
            _ => None,
        })
        .expect("the request carries a streamer context");
    assert_eq!(streamer_context.playback_cookie, b"cookie-bytes");
    assert!(
        Reader::new(&log[0].body)
            .filter_map(Result::ok)
            .any(|(number, _)| number == wire::request::STREAMER_CONTEXT),
        "even the first request has a streamer context (identity)"
    );
}

#[tokio::test]
async fn seek_restarts_the_stream_at_the_new_time() {
    let (mut session, log) = start(vec![
        ScriptResponse::ump(vec![segment_parts(0, 137, b"A", 0, 4000)]),
        // The driver parks in this body; the seek must interrupt it.
        ScriptResponse::endless(),
        ScriptResponse::ump(vec![segment_parts(0, 137, b"B", 5_000, 1_000)]),
    ]);
    // Wait for the first segment, then ask for a different position.
    let first = session.next_item().await;
    assert!(matches!(first, Some(SabrItem::Segment(_))));
    session.seek(5_000);
    drain(&mut session).await;
    let log = requests(&log);
    let starts: Vec<i64> = log
        .iter()
        .skip(1)
        .filter_map(|entry| request_int64(&entry.body, 4)) // mediaStartTimeMs
        .collect();
    assert!(
        starts.contains(&5_000),
        "after the seek a request must start at 5000 ms, got {starts:?}"
    );
}

/// With a PO token in the input (botguard on, yt-sabr-4a), it goes into
/// streamerContext field 2 of EVERY request the driver sends (its
/// encoding itself is pinned by the hand-computed bytes test in
/// messages_tests), and never into the request URL.
#[tokio::test]
async fn po_token_is_sent_in_every_request_body_never_in_the_url() {
    let token: &[u8] = b"content-po-token";
    let expected = {
        // field 2 (streamerContext.poToken is itself nested, but the
        // token bytes appear verbatim under a tag+len prefix).
        let mut marker = vec![0x12, token.len() as u8];
        marker.extend_from_slice(token);
        marker
    };
    let transport = ScriptedTransport::new(vec![
        ScriptResponse::ump(vec![segment_parts(0, 137, b"D", 0, 1000)]),
        ScriptResponse::ump(vec![]),
    ]);
    let log_arc = transport.requests();
    let mut input = fake_input();
    input.po_token = Some(token.to_vec());
    let mut session = SabrSession::start(input, transport).expect("a valid input starts");
    drain(&mut session).await;
    let log = requests(&log_arc);
    assert!(
        log.len() >= 2,
        "the driver must have sent more than one request"
    );
    for entry in &log {
        assert!(
            entry.body.windows(expected.len()).any(|w| w == expected),
            "every request body must carry the PO token under field 2"
        );
        assert!(
            !entry.url.contains("content-po-token"),
            "the PO token must never appear in the request URL"
        );
    }
    // Without a token, no such marker appears (today's IOS path).
    let transport = ScriptedTransport::new(vec![ScriptResponse::ump(vec![])]);
    let log_arc = transport.requests();
    let mut session = SabrSession::start(fake_input(), transport).expect("starts without a token");
    drain(&mut session).await;
    let log = requests(&log_arc);
    assert!(
        !log.iter()
            .any(|entry| entry.body.windows(expected.len()).any(|w| w == expected)),
        "no token, no marker"
    );
}

#[tokio::test]
async fn debug_output_redacts_every_credential() {
    let mut input = fake_input();
    input.url = "https://sabr.invalid/SECRETPATH".to_string();
    input.ustreamer_config = "!!!not base64!!!".to_string();
    input.po_token = Some(b"SECRETTOKEN".to_vec());
    input.player_response_context = Some(b"SECRETCtx".to_vec());
    let rendered = format!("{input:?}");
    for secret in ["SECRETPATH", "SECRETTOKEN", "SECRETCtx"] {
        assert!(
            !rendered.contains(secret),
            "Debug must never print {secret}"
        );
    }
    assert!(rendered.contains("redacted"), "the redactions are visible");

    // Start refuses the bad config, and the error echoes no values.
    let error = match SabrSession::start(input, ScriptedTransport::new(Vec::new())) {
        Err(error) => error,
        Ok(session) => {
            session.request_close();
            panic!("the config is not valid base64url, so start must fail");
        }
    };
    let rendered = error.to_string();
    assert!(
        !rendered.contains("SECRETPATH"),
        "errors never echo the url"
    );
    assert!(
        !rendered.contains("not base64"),
        "errors never echo the config"
    );
}

#[tokio::test]
async fn obviously_bad_input_is_rejected_up_front() {
    let mut input = fake_input();
    input.url = "http://sabr.invalid/signed-path".to_string();
    assert!(matches!(
        SabrSession::start(input, ScriptedTransport::new(Vec::new())),
        Err(SabrError::InvalidInput(_))
    ));

    let mut input = fake_input();
    input.video_formats.clear();
    input.audio_formats.clear();
    assert!(matches!(
        SabrSession::start(input, ScriptedTransport::new(Vec::new())),
        Err(SabrError::InvalidInput(_))
    ));
}

#[tokio::test]
async fn server_error_part_terminates_the_session() {
    let mut w = Writer::new();
    w.put_string(1, "internal-error"); // errorType
    w.put_int32(2, 42); // code
    let part = ump_part(crate::ump::part_type::SABR_ERROR, &w.into_bytes());
    let (mut session, _log) = start(vec![ScriptResponse::ump(vec![part])]);
    drain(&mut session).await;
    match session.terminal_error() {
        Some(SabrError::Server { error_type, code }) => {
            assert_eq!(error_type, "internal-error");
            assert_eq!(code, 42);
        }
        other => panic!("expected the server error part to terminate, got {other:?}"),
    }
}

#[tokio::test]
async fn close_stops_the_driver_promptly() {
    // A response whose body never ends: only steering can stop the driver.
    let (mut session, _log) = start(vec![ScriptResponse::endless()]);
    session.request_close();
    let mut guard = 0;
    while let Some(item) = session.next_item().await {
        guard += 1;
        if guard > 1_000 {
            panic!("the session must end after a close");
        }
        if matches!(item, SabrItem::EndOfStream) {
            break;
        }
    }
    assert!(session.terminal_error().is_none(), "a close is clean");
}

#[tokio::test]
async fn unknown_part_types_are_observed_not_fatal() {
    let mut response = Vec::new();
    response.extend_from_slice(&ump_part(99, b"whatever"));
    response.extend_from_slice(&segment_parts(0, 137, b"D", 0, 1000));
    let (mut session, _log) = start(vec![ScriptResponse::ump(vec![response])]);
    let items = drain(&mut session).await;
    assert_eq!(segments(&items).len(), 1, "an unknown part is ignored");
    // classify itself agrees that 99 is unknown:
    assert!(matches!(
        classify(99, &Bytes::from_static(b"x")),
        Ok(DecodedPart::Unknown { part_type: 99, .. })
    ));
}

/// Segment times are the server's varints: a start near `i64::MAX` plus a
/// duration must not overflow (it panicked the driver task in debug).
#[tokio::test]
async fn hostile_segment_times_do_not_overflow() {
    let mut response = segment_parts(0, 137, b"A", i64::MAX, 1000);
    response.extend_from_slice(&segment_parts(1, 137, b"B", 0, 1000));
    let (mut session, _log) = start(vec![ScriptResponse::ump(vec![response])]);
    let items = drain(&mut session).await;
    assert_eq!(
        segments(&items).len(),
        2,
        "both segments are delivered; the driver survived the first"
    );
}

/// Protection statuses are kept as evidence, but a server repeating the
/// part cannot grow the record without bound.
#[tokio::test]
async fn recorded_protection_statuses_are_bounded() {
    let mut response = Vec::new();
    for _ in 0..(MAX_RECORDED_PROTECTION_STATUSES + 10) {
        response.extend_from_slice(&protection_part(1, 0));
    }
    response.extend_from_slice(&segment_parts(0, 137, b"D", 0, 1000));
    let (mut session, _log) = start(vec![ScriptResponse::ump(vec![response])]);
    let items = drain(&mut session).await;
    assert_eq!(segments(&items).len(), 1, "status 1 lets media through");
    assert_eq!(
        session.protection_status_values().len(),
        MAX_RECORDED_PROTECTION_STATUSES,
        "the record stops at its cap"
    );
}

// ── Assembly cap (decisions-d3, item 22) ─────────────────────────────

/// Many segments opened at once, each half-received, end the session
/// once their bytes together pass the assembly cap; nothing half-received
/// is delivered.
#[tokio::test]
async fn half_received_segments_past_the_assembly_cap_end_the_session() {
    let mut response = Vec::new();
    for header_id in 0..10u8 {
        response.extend_from_slice(&media_header_part(
            u64::from(header_id),
            137,
            false,
            i32::from(header_id),
            i64::from(header_id) * 1000,
            1000,
        ));
        response.extend_from_slice(&media_part(header_id, &[0xAB; 20]));
    }
    let transport = ScriptedTransport::new(vec![ScriptResponse::ump(vec![response])]);
    let mut session =
        SabrSession::start_with_assembly_cap(fake_input(), transport, 100).expect("starts");
    let items = drain(&mut session).await;
    assert!(segments(&items).is_empty(), "no segment was completed");
    assert!(
        matches!(session.terminal_error(), Some(SabrError::SegmentTooLarge)),
        "200 open bytes past a 100-byte cap end the session, got {:?}",
        session.terminal_error()
    );
}

/// The cap counts only open segments: completed ones leave it, so a long
/// run of segments, each under the cap, streams through.
#[tokio::test]
async fn completed_segments_do_not_count_against_the_assembly_cap() {
    let mut response = Vec::new();
    for sequence in 0..10 {
        response.extend_from_slice(&segment_parts(
            sequence,
            137,
            &[0xCD; 60],
            i64::from(sequence) * 1000,
            1000,
        ));
    }
    let transport = ScriptedTransport::new(vec![ScriptResponse::ump(vec![response])]);
    let mut session =
        SabrSession::start_with_assembly_cap(fake_input(), transport, 100).expect("starts");
    let items = drain(&mut session).await;
    assert_eq!(segments(&items).len(), 10, "every segment fits on its own");
    assert!(
        !matches!(session.terminal_error(), Some(SabrError::SegmentTooLarge)),
        "the cap never fired"
    );
}

/// A zero cap is nonsense and is rejected before anything starts.
#[tokio::test]
async fn a_zero_assembly_cap_is_rejected() {
    let started =
        SabrSession::start_with_assembly_cap(fake_input(), ScriptedTransport::new(Vec::new()), 0);
    assert!(
        matches!(started, Err(SabrError::InvalidInput(_))),
        "a zero cap must not start a session"
    );
}

/// Headers that claim huge sizes reserve no more than the cap between
/// them: the size hint is only a hint, and memory is spent on bytes
/// that arrive.
#[tokio::test]
async fn size_hints_reserve_at_most_the_assembly_cap() {
    const CAP: usize = 1024 * 1024;
    let input = fake_input();
    let mut vars = DriverVars::new(
        &input,
        Vec::new(),
        DriverSetup {
            cells: SharedCells {
                protection_statuses: Arc::default(),
                server_wait: Arc::default(),
            },
            pins: SabrPinHandle::new(&input),
            max_assembling_bytes: CAP,
        },
    );
    let (tx, _rx) = mpsc::channel(MAX_QUEUED_ITEMS);
    for header_id in 0..=u64::from(u8::MAX) {
        let header = crate::messages::SabrMediaHeader {
            header_id,
            itag: 137,
            sequence_number: i32::try_from(header_id).expect("small"),
            segment_length_bytes: Some(i64::MAX),
            ..crate::messages::SabrMediaHeader::default()
        };
        handle_part(DecodedPart::MediaHeader(header), &mut vars, &tx)
            .await
            .expect("a header is accepted");
    }
    assert_eq!(vars.assembling.len(), 256, "every header is open");
    let reserved = reserved_bytes(&vars);
    assert!(
        reserved <= CAP,
        "256 headers claiming i64::MAX reserved {reserved} bytes, cap {CAP}"
    );
}

/// Part-type counts are diagnostics: a server inventing a new part type
/// per part cannot grow the table without bound.
#[test]
fn observed_part_types_are_bounded() {
    let distinct = u32::try_from(MAX_OBSERVED_PART_TYPES).expect("small") + 10;
    let mut observed = std::collections::BTreeMap::new();
    for part_type in 1000..1000 + distinct {
        count_part_type(&mut observed, part_type);
    }
    assert_eq!(observed.len(), MAX_OBSERVED_PART_TYPES);
    // A type already counted keeps counting past the cap.
    count_part_type(&mut observed, 1000);
    assert_eq!(observed.get(&1000), Some(&2));
}

// ── Request shape: PREPARATION vs playback (yt-sabr-3d) ──────────────

/// The nested messages of one top-level request field, in order.
pub(crate) fn request_messages(body: &[u8], field: u32) -> Vec<Vec<u8>> {
    Reader::new(body)
        .filter_map(Result::ok)
        .filter_map(|(number, value)| match (number, value) {
            (n, Value::LengthDelimited(bytes)) if n == field => Some(bytes.to_vec()),
            _ => None,
        })
        .collect()
}

/// The itags of the `FormatId` messages in one repeated request field.
pub(crate) fn request_format_itags(body: &[u8], field: u32) -> Vec<i64> {
    request_messages(body, field)
        .iter()
        .map(|format| {
            Reader::new(format)
                .find_map(|entry| match entry {
                    Ok((1, Value::Varint(itag))) => Some(itag as i64),
                    _ => None,
                })
                .unwrap_or(0)
        })
        .collect()
}

/// One varint value of one field of a nested message (first match).
fn varint_field(message: &[u8], field: u32) -> Option<u64> {
    Reader::new(message).find_map(|entry| match entry {
        Ok((number, Value::Varint(v))) if number == field => Some(v),
        _ => None,
    })
}

fn fixed32_field(message: &[u8], field: u32) -> Option<u32> {
    Reader::new(message).find_map(|entry| match entry {
        Ok((number, Value::Fixed32(v))) if number == field => Some(v),
        _ => None,
    })
}

/// A video init segment: receiving it makes the NEXT request a playback
/// request (media start time present).
pub(crate) fn init_segment_parts(header_id: u8, itag: i32) -> Vec<u8> {
    let mut out = media_header_part(u64::from(header_id), itag, true, i32::from(header_id), 0, 0);
    out.extend_from_slice(&media_part(header_id, b"I"));
    out.extend_from_slice(&media_end_part());
    out
}

/// The fixture audio format's init push (its `lastModified` is 0).
pub(crate) fn audio_init_parts(header_id: u8) -> Vec<u8> {
    let mut out = media_header_part_lmt(u64::from(header_id), 140, 0, true, 0, 0, 0);
    out.extend_from_slice(&media_part(header_id, b"A"));
    out.extend_from_slice(&media_end_part());
    out
}

#[tokio::test]
async fn preparation_request_has_no_active_tracks_and_no_start_time() {
    let (mut session, log) = start(vec![ScriptResponse::ump(vec![])]);
    drain(&mut session).await;
    let body = &requests(&log)[0].body;
    assert!(
        request_messages(body, 2).is_empty(),
        "a PREPARATION request declares no active tracks (field 2)"
    );
    assert!(
        request_int64(body, 4).is_none(),
        "a PREPARATION request sends no mediaStartTimeMs (field 4)"
    );
}

#[tokio::test]
async fn playback_request_declares_active_tracks_in_field_2() {
    let (mut session, log) = start(vec![
        ScriptResponse::ump(vec![init_segment_parts(0, 137), audio_init_parts(1)]),
        ScriptResponse::ump(vec![]),
    ]);
    drain(&mut session).await;
    let log = requests(&log);
    assert!(log.len() >= 2, "the driver re-requests after the init");
    let body = &log[1].body;
    assert_eq!(
        request_int64(body, 4),
        Some(0),
        "a playback request carries mediaStartTimeMs"
    );
    let mut itags = request_format_itags(body, 2);
    itags.sort_unstable();
    assert_eq!(
        itags,
        vec![137, 140],
        "field 2 declares exactly the active video + audio tracks"
    );
}

#[tokio::test]
async fn field_2_never_declares_one_itag_twice() {
    // A muxed head format: the audio ladder starts with the same itag
    // as the video ladder. The active audio must be dropped, so the
    // request carries the itag once.
    let mut input = fake_input();
    input.audio_formats[0].itag = input.video_formats[0].itag;
    let transport = ScriptedTransport::new(vec![
        ScriptResponse::ump(vec![init_segment_parts(0, 137)]),
        ScriptResponse::ump(vec![]),
    ]);
    let log = transport.requests();
    let mut session = SabrSession::start(input, transport).expect("fake session starts");
    drain(&mut session).await;
    let log = requests(&log);
    assert!(log.len() >= 2);
    let mut itags = request_format_itags(&log[1].body, 2);
    itags.sort_unstable();
    itags.dedup();
    assert_eq!(
        request_format_itags(&log[1].body, 2).len(),
        itags.len(),
        "no itag appears as both active audio and active video"
    );
    assert_eq!(itags, vec![137]);
}

#[tokio::test]
async fn playback_request_reports_the_full_abr_state() {
    let (mut session, log) = start(vec![
        ScriptResponse::ump(vec![init_segment_parts(0, 137)]),
        ScriptResponse::ump(vec![]),
    ]);
    drain(&mut session).await;
    let log = requests(&log);
    let state = request_messages(&log[1].body, 1)
        .into_iter()
        .next()
        .expect("the playback request carries a ClientAbrState");
    // Viewport from the active video format (f18/f19), resolution class
    // f21, bandwidth f23, player time f28, visibility f34, rate f35.
    assert_eq!(varint_field(&state, 18), Some(1920));
    assert_eq!(varint_field(&state, 19), Some(1080));
    assert_eq!(varint_field(&state, 21), Some(1080));
    assert!(
        varint_field(&state, 23).is_some_and(|b| b > 0),
        "the playback state reports a bandwidth estimate"
    );
    assert_eq!(varint_field(&state, 34), Some(1), "visible");
    assert_eq!(
        fixed32_field(&state, 35),
        Some(1.0f32.to_bits()),
        "playback rate 1.0"
    );
    // Both track types exist, so f40 (track modes) stays omitted.
    assert_eq!(varint_field(&state, 40), None);
}

#[tokio::test]
async fn buffered_range_stops_at_a_hole_and_reports_segment_indices() {
    // Segments 0 (0-4s), 1 (4-8s) and 3 (12-16s) arrive: segment 2 is
    // missing, so the advertised range must end at segment 1 / 8 000 ms,
    // never past the hole.
    let mut response = segment_parts(0, 137, b"A", 0, 4_000);
    response.extend_from_slice(&segment_parts(1, 137, b"B", 4_000, 4_000));
    response.extend_from_slice(&segment_parts(3, 137, b"D", 12_000, 4_000));
    let (mut session, log) = start(vec![
        ScriptResponse::ump(vec![response]),
        ScriptResponse::ump(vec![]),
    ]);
    drain(&mut session).await;
    let log = requests(&log);
    assert!(log.len() >= 2);
    let ranges = request_messages(&log[1].body, 3);
    assert_eq!(ranges.len(), 1, "one range for the one buffered format");
    let range = &ranges[0];
    let itag = Reader::new(range)
        .find_map(|entry| match entry {
            Ok((1, Value::LengthDelimited(format))) => Some(
                Reader::new(format)
                    .find_map(|entry| match entry {
                        Ok((1, Value::Varint(itag))) => Some(itag as i32),
                        _ => None,
                    })
                    .unwrap_or(0),
            ),
            _ => None,
        })
        .expect("the range names its format");
    assert_eq!(itag, 137);
    assert_eq!(
        varint_field(range, 3).unwrap_or(0),
        8_000,
        "duration ends at the last contiguous segment, not the hole"
    );
    assert_eq!(varint_field(range, 4), Some(0), "first segment index");
    assert_eq!(
        varint_field(range, 5),
        Some(1),
        "last contiguous segment index"
    );
}

#[tokio::test]
async fn every_request_carries_the_innertube_client_identity() {
    let (mut session, log) = start(vec![ScriptResponse::ump(vec![])]);
    drain(&mut session).await;
    let body = &requests(&log)[0].body;
    let context = request_messages(body, wire::request::STREAMER_CONTEXT)
        .into_iter()
        .next()
        .expect("every request carries a streamer context");
    let context = StreamerContext::from_bytes(&context).expect("our own request parses");
    let info = context.client_info.expect("the identity is always sent");
    // The test identity mirrors the extractor's IOS client constants.
    assert_eq!(info.client_name, 5, "IOS is clientName 5");
    assert_eq!(info.client_version, "20.03.02");
    assert_eq!(info.os_name, "iPhone");
    assert_eq!(info.os_version, "18.2.1.22C161");
    assert_eq!(info.device_model, "iPhone16,2");
    assert!(info.hl == "en");
}

#[tokio::test]
async fn protection_status_values_are_recorded_as_evidence() {
    let (mut session, _log) = start(vec![ScriptResponse::ump(vec![protection_part(2, 3)])]);
    drain(&mut session).await;
    assert_eq!(
        session.protection_status_values(),
        vec![2],
        "the 58 status value is recorded for the caller"
    );
    assert!(matches!(
        session.terminal_error(),
        Some(SabrError::Protection { status: 2, .. })
    ));
}

// ── Format pinning (yt-sabr-4d) ──────────────────────────────────────

/// A two-rung video ladder: the 2160p head and the 480p rung a player
/// actually plays.
fn ladder_input() -> SabrStartInput {
    let mut input = fake_input();
    input.video_formats = vec![
        SabrFormat {
            itag: 313,
            last_modified: Some("1735000000000".to_string()),
            xtags: String::new(),
            width: 3840,
            height: 2160,
            bitrate_bits_per_sec: 16_000_000,
        },
        SabrFormat {
            itag: 243,
            last_modified: Some("1735000000000".to_string()),
            xtags: String::new(),
            width: 854,
            height: 480,
            bitrate_bits_per_sec: 1_000_000,
        },
    ];
    input
}

fn format_id(itag: i32) -> FormatId {
    FormatId {
        itag,
        last_modified: MEDIA_LAST_MODIFIED,
        xtags: String::new(),
    }
}

#[tokio::test]
async fn a_pinned_format_becomes_the_active_and_only_preferred_track() {
    let transport = ScriptedTransport::new(vec![
        ScriptResponse::ump(vec![init_segment_parts(0, 243), audio_init_parts(1)]),
        ScriptResponse::ump(vec![]),
    ]);
    let log = transport.requests();
    let mut session = SabrSession::start(ladder_input(), transport).expect("fake session starts");
    // The test runtime is single-threaded: the driver has not run yet,
    // so the pin is in place before the first request is built.
    session.pin_handle().pin(&format_id(243));
    drain(&mut session).await;
    let log = requests(&log);
    assert!(log.len() >= 2, "the driver re-requests after the init");

    // PREPARATION keeps the whole ladder preferred, so every init comes.
    assert_eq!(request_format_itags(&log[0].body, 17), vec![313, 243]);

    let body = &log[1].body;
    let mut active = request_format_itags(body, 2);
    active.sort_unstable();
    assert_eq!(active, vec![140, 243], "field 2 carries the pinned video");
    assert_eq!(
        request_format_itags(body, 17),
        vec![243],
        "preferred video narrows to the pinned format"
    );
    assert_eq!(
        request_format_itags(body, 16),
        vec![140],
        "an unpinned track keeps its full preferred list"
    );
    let state = request_messages(body, 1)
        .into_iter()
        .next()
        .expect("the playback request carries a ClientAbrState");
    assert_eq!(varint_field(&state, 18), Some(854));
    assert_eq!(varint_field(&state, 19), Some(480));
    assert_eq!(varint_field(&state, 21), Some(480));
    assert_eq!(
        varint_field(&state, 23),
        Some((1_000_000 + 128_000) / 8),
        "the bandwidth estimate is the pinned bitrates"
    );
}

#[tokio::test]
async fn the_first_pushed_init_is_adopted_until_a_player_pins() {
    // YouTube starts 243 (its own choice); the next request must not
    // report the 2160p ladder head, or YouTube ramps away from 243.
    let transport = ScriptedTransport::new(vec![
        ScriptResponse::ump(vec![init_segment_parts(0, 243), audio_init_parts(1)]),
        ScriptResponse::ump(vec![]),
    ]);
    let log = transport.requests();
    let mut session = SabrSession::start(ladder_input(), transport).expect("fake session starts");
    drain(&mut session).await;
    let log = requests(&log);
    assert!(
        log.len() >= 2,
        "expected a follow-up request, got {}",
        log.len()
    );
    assert_eq!(request_format_itags(&log[1].body, 17), vec![243]);
    let mut active = request_format_itags(&log[1].body, 2);
    active.sort_unstable();
    assert_eq!(active, vec![140, 243]);
}

#[tokio::test]
async fn a_player_pin_overrides_the_adopted_format() {
    let transport = ScriptedTransport::new(vec![
        ScriptResponse::ump(vec![init_segment_parts(0, 243)]),
        ScriptResponse::ump(vec![]),
    ]);
    let log = transport.requests();
    let mut session = SabrSession::start(ladder_input(), transport).expect("fake session starts");
    session.pin_handle().pin(&format_id(313));
    drain(&mut session).await;
    let log = requests(&log);
    assert!(
        log.len() >= 2,
        "expected a follow-up request, got {}",
        log.len()
    );
    assert_eq!(request_format_itags(&log[1].body, 17), vec![313]);
}

#[tokio::test]
async fn without_any_init_or_pin_the_ladder_head_and_full_preferences_stay() {
    let transport = ScriptedTransport::new(vec![ScriptResponse::ump(vec![])]);
    let log = transport.requests();
    let mut session = SabrSession::start(ladder_input(), transport).expect("fake session starts");
    session.pin_handle().pin(&format_id(999)); // unknown: ignored
    drain(&mut session).await;
    let log = requests(&log);
    assert_eq!(request_format_itags(&log[0].body, 17), vec![313, 243]);
}

// ── Drive deferral (yt-sabr-4d) ──────────────────────────────────────

#[tokio::test]
async fn a_drive_waits_while_the_response_is_still_delivering() {
    // Live 2026-12-06: abandoning a response mid-segment makes YouTube
    // resend that segment from its start, so an eager drive got about
    // one segment per request. A drive must let a delivering response
    // run, and re-post only once it falls silent.
    let parts: Vec<Vec<u8>> = (1u8..=4)
        .map(|i| segment_parts(i, 137, b"payload", i64::from(i - 1) * 5_000, 5_000))
        .collect();
    let transport = ScriptedTransport::new(vec![
        ScriptResponse::ump_paced_open(parts, std::time::Duration::from_millis(150)),
        ScriptResponse::ump(vec![]),
    ]);
    let log = transport.requests();
    let mut session = SabrSession::start(fake_input(), transport).expect("fake session starts");
    let mut delivered = 0;
    while delivered < 4 {
        match session.next_item().await {
            Some(SabrItem::Segment(_)) => {
                delivered += 1;
                if delivered == 1 {
                    session.drive();
                }
            }
            Some(SabrItem::EndOfStream) | None => break,
            Some(_) => {}
        }
    }
    assert_eq!(
        delivered, 4,
        "every paced segment arrives despite the drive"
    );
    assert_eq!(
        log.lock().expect("test lock").len(),
        1,
        "no re-post while the response was delivering"
    );
    drain(&mut session).await;
    assert!(
        log.lock().expect("test lock").len() >= 2,
        "the pending drive re-posts once the response is quiet"
    );
}

// ── SABR contexts (parts 57 / 59, yt-sabr-4d desktop) ────────────────

fn context_update_part(
    context_type: i32,
    value: &[u8],
    send_by_default: bool,
    write_policy: i32,
) -> Vec<u8> {
    let mut w = Writer::new();
    w.put_int32(1, context_type);
    w.put_bytes(3, value);
    w.put_bool(4, send_by_default);
    if write_policy != 0 {
        w.put_int32(5, write_policy);
    }
    ump_part(crate::ump::part_type::SABR_CONTEXT_UPDATE, &w.into_bytes())
}

fn sending_policy_part(start: &[i32], stop: &[i32], discard: &[i32]) -> Vec<u8> {
    let mut w = Writer::new();
    for &t in start {
        w.put_int32(1, t);
    }
    // Packed, as protobuf encoders emit repeated scalars by default.
    let mut packed = Vec::new();
    for &t in stop {
        packed.push(u8::try_from(t).expect("small test type"));
    }
    if !packed.is_empty() {
        w.put_bytes(2, &packed);
    }
    for &t in discard {
        w.put_int32(3, t);
    }
    ump_part(
        crate::ump::part_type::SABR_CONTEXT_SENDING_POLICY,
        &w.into_bytes(),
    )
}

/// (type, value) of every SABR context in a request, and its unsent types.
fn request_contexts(body: &[u8]) -> (Vec<(u64, Vec<u8>)>, Vec<u64>) {
    let context = request_messages(body, 19)
        .into_iter()
        .next()
        .expect("every request carries a streamer context");
    let sent = request_messages(&context, 5)
        .iter()
        .map(|ctx| {
            let context_type = varint_field(ctx, 1).unwrap_or(0);
            let value = request_messages(ctx, 2)
                .into_iter()
                .next()
                .unwrap_or_default();
            (context_type, value)
        })
        .collect();
    let unsent = Reader::new(&context)
        .filter_map(Result::ok)
        .filter_map(|(number, value)| match value {
            Value::Varint(v) if number == 6 => Some(v),
            _ => None,
        })
        .collect();
    (sent, unsent)
}

#[tokio::test]
async fn a_sabr_context_update_is_echoed_on_the_next_request() {
    let (mut session, log) = start(vec![
        ScriptResponse::ump(vec![context_update_part(5, b"ctx-a", true, 0)]),
        ScriptResponse::ump(vec![]),
    ]);
    drain(&mut session).await;
    let log = requests(&log);
    assert!(
        log.len() >= 2,
        "expected a follow-up request, got {}",
        log.len()
    );
    let (first, _) = request_contexts(&log[0].body);
    assert!(first.iter().all(|(t, _)| *t != 5), "nothing to echo yet");
    let (sent, unsent) = request_contexts(&log[1].body);
    assert!(
        sent.contains(&(5, b"ctx-a".to_vec())),
        "the stored context is echoed: {sent:?}"
    );
    assert!(
        unsent.is_empty(),
        "every stored context is active: {unsent:?}"
    );
}

#[tokio::test]
async fn keep_existing_does_not_overwrite_and_policy_steers_sending() {
    let (session, log) = start(vec![
        ScriptResponse::ump(vec![
            context_update_part(5, b"first", true, 0),
            context_update_part(5, b"second", true, 2), // KEEP_EXISTING
            context_update_part(7, b"seven", false, 0),
            context_update_part(9, b"nine", true, 0),
        ]),
        ScriptResponse::ump(vec![sending_policy_part(&[7], &[5], &[9])]),
        ScriptResponse::ump(vec![]),
    ]);
    // Three media-less answers park the driver (it waits for steering):
    // close once all three requests went out.
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    session.close().await;
    let log = requests(&log);
    assert!(
        log.len() >= 3,
        "expected two follow-up requests, got {}",
        log.len()
    );
    let (sent, unsent) = request_contexts(&log[1].body);
    assert!(sent.contains(&(5, b"first".to_vec())), "kept: {sent:?}");
    assert!(sent.contains(&(9, b"nine".to_vec())));
    assert_eq!(
        unsent,
        vec![7],
        "a stored but inactive type is reported unsent"
    );
    let (sent, unsent) = request_contexts(&log[2].body);
    let types: Vec<u64> = sent.iter().map(|(t, _)| *t).filter(|t| *t != 0).collect();
    assert_eq!(types, vec![7], "start 7, stop 5, discard 9: {sent:?}");
    assert_eq!(unsent, vec![5]);
}

#[tokio::test]
async fn field_2_omits_active_formats_without_an_init() {
    // Desktop web, live 2026-12-06: declaring a format in field 2 tells
    // YouTube we hold its init, so it pushed media and never the init.
    let (mut session, log) = start(vec![
        ScriptResponse::ump(vec![init_segment_parts(0, 137)]),
        ScriptResponse::ump(vec![]),
    ]);
    drain(&mut session).await;
    let log = requests(&log);
    assert!(
        log.len() >= 2,
        "expected a follow-up request, got {}",
        log.len()
    );
    assert_eq!(
        request_format_itags(&log[1].body, 2),
        vec![137],
        "the audio track has no init yet: not declared"
    );
}

// ── Steered responses are not empty answers (yt-sabr follow-up) ──────

#[tokio::test]
async fn seeks_that_abandon_silent_responses_do_not_end_the_session() {
    // Live 2026-12-06: a browser seek plus drives abandoned several
    // media-less responses in a row, and the session ended as a
    // "redirect loop" although nothing redirected.
    let mut script: Vec<ScriptResponse> =
        (0..5).map(|_| ScriptResponse::ump_open(vec![])).collect();
    script.push(ScriptResponse::ump(vec![segment_parts(
        1, 137, b"media", 0, 5_000,
    )]));
    let (mut session, _log) = start(script);
    for step in 0..5_i64 {
        // Let the driver post and park on the silent response first.
        tokio::time::sleep(std::time::Duration::from_millis(30)).await;
        session.seek(step * 10_000);
    }
    let items = drain(&mut session).await;
    assert!(
        !segments(&items).is_empty(),
        "the session survives the seeks and delivers media"
    );
    assert!(
        !matches!(session.terminal_error(), Some(SabrError::RedirectLoop)),
        "no redirect loop without a redirect"
    );
}

#[tokio::test]
async fn empty_answers_park_the_driver_until_the_consumer_steers() {
    // Live 2026-12-06: past the end of the video YouTube answers empty;
    // the session must wait for a seek (to an evicted segment), not fail.
    let mut script: Vec<ScriptResponse> = (0..3).map(|_| ScriptResponse::ump(vec![])).collect();
    script.push(ScriptResponse::ump(vec![segment_parts(
        1, 137, b"media", 0, 5_000,
    )]));
    let (mut session, log) = start(script);
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    assert_eq!(
        log.lock().expect("test lock").len(),
        3,
        "parked after three empty answers: no fourth request on its own"
    );
    assert!(
        session.terminal_error().is_none(),
        "parking is not a failure"
    );
    session.seek(0);
    let items = drain(&mut session).await;
    assert!(!segments(&items).is_empty(), "the seek resumes delivery");
}

/// A seek applies once: the request after the seek's own answer goes on
/// from where delivery got to. Re-applying the last seek on every request
/// restarted delivery at the old target and dropped the buffer report
/// each time (seek ping-pong, measured 2026-12-19).
#[tokio::test]
async fn a_seek_applies_to_one_request_only() {
    let (mut session, log) = start(vec![
        ScriptResponse::ump(vec![segment_parts(0, 137, b"A", 0, 4000)]),
        // The driver parks in this body; the seek must interrupt it.
        ScriptResponse::endless(),
        ScriptResponse::ump(vec![segment_parts(0, 137, b"B", 5_000, 1_000)]),
        ScriptResponse::ump(vec![segment_parts(1, 137, b"C", 6_000, 1_000)]),
    ]);
    let first = session.next_item().await;
    assert!(matches!(first, Some(SabrItem::Segment(_))));
    session.seek(5_000);
    drain(&mut session).await;
    let starts: Vec<i64> = requests(&log)
        .iter()
        .skip(1)
        .filter_map(|entry| request_int64(&entry.body, 4)) // mediaStartTimeMs
        .collect();
    let seek_at = starts
        .iter()
        .position(|start| *start == 5_000)
        .unwrap_or_else(|| panic!("the seek request is missing: {starts:?}"));
    assert_eq!(
        starts.get(seek_at + 1),
        Some(&6_000),
        "the request after the seek's answer continues at 6000 ms, got {starts:?}"
    );
}

/// A drive with a target that wakes a parked driver reports that target:
/// the wait already marked the control as seen, and the target was lost
/// (the request went out from the 213 s frontier, measured 2026-12-19).
#[tokio::test]
async fn a_drive_target_wakes_a_parked_driver_at_that_position() {
    let mut script = vec![ScriptResponse::ump(vec![segment_parts(
        0, 137, b"A", 0, 5_000,
    )])];
    script.extend((0..3).map(|_| ScriptResponse::ump(vec![])));
    script.push(ScriptResponse::ump(vec![segment_parts(
        1, 137, b"B", 2_000, 1_000,
    )]));
    let (mut session, log) = start(script);
    let first = session.next_item().await;
    assert!(matches!(first, Some(SabrItem::Segment(_))));
    for _ in 0..100 {
        if log.lock().expect("test lock").len() >= 4 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    assert_eq!(
        log.lock().expect("test lock").len(),
        4,
        "parked after three empty answers"
    );
    session.drive_from(2_000);
    drain(&mut session).await;
    // Request 0 is the preparation (no start); 1..=3 the empty answers.
    let starts: Vec<Option<i64>> = requests(&log)
        .iter()
        .map(|entry| request_int64(&entry.body, 4))
        .collect();
    assert_eq!(
        starts.get(4),
        Some(&Some(2_000)),
        "the woken request starts at the drive target, got {starts:?}"
    );
}

/// A seek reaches a request whose headers never arrive: YouTube may hold
/// a request at the end of a video, and a seek back (a quality switch)
/// then waited forever (measured 2026-12-19, IOS client).
#[tokio::test]
async fn a_seek_interrupts_a_request_still_waiting_for_its_headers() {
    let (mut session, log) = start(vec![
        ScriptResponse::ump(vec![segment_parts(0, 137, b"A", 0, 4000)]),
        ScriptResponse::held(),
        ScriptResponse::ump(vec![segment_parts(0, 137, b"B", 5_000, 1_000)]),
    ]);
    let first = session.next_item().await;
    assert!(matches!(first, Some(SabrItem::Segment(_))));
    for _ in 0..100 {
        if log.lock().expect("test lock").len() >= 2 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    session.seek(5_000);
    let items = drain(&mut session).await;
    assert!(
        segments(&items)
            .iter()
            .any(|segment| segment.start_ms == 5_000),
        "the seek gets through and delivers the segment at 5000 ms"
    );
    let starts: Vec<Option<i64>> = requests(&log)
        .iter()
        .map(|entry| request_int64(&entry.body, 4))
        .collect();
    assert_eq!(
        starts.get(2),
        Some(&Some(5_000)),
        "the request after the held one seeks, got {starts:?}"
    );
}

/// A seek that ends a policy backoff early is applied: the backoff wait
/// marked it seen and dropped it, and the next request went out from the
/// old position (IOS answers near the end of a video, 2026-12-19).
#[tokio::test(start_paused = true)]
async fn a_seek_during_a_backoff_is_applied() {
    let (mut session, log) = start(vec![
        ScriptResponse::ump(vec![
            segment_parts(0, 137, b"A", 0, 4000),
            policy_part(5_000, b""),
        ]),
        ScriptResponse::ump(vec![segment_parts(0, 137, b"B", 20_000, 1_000)]),
    ]);
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }
    assert_eq!(
        log.lock().expect("test lock").len(),
        1,
        "the driver sits in the backoff"
    );
    session.seek(20_000);
    let items = drain(&mut session).await;
    assert!(
        segments(&items)
            .iter()
            .any(|segment| segment.start_ms == 20_000),
        "the seek's answer is delivered"
    );
    let starts: Vec<Option<i64>> = requests(&log)
        .iter()
        .map(|entry| request_int64(&entry.body, 4))
        .collect();
    assert_eq!(
        starts.get(1),
        Some(&Some(20_000)),
        "the request after the backoff seeks, got {starts:?}"
    );
}

/// A dropped connection is re-posted, not the end of the session: one
/// network error ended it and every later segment answered 502 (live
/// 2026-12-19). An HTTP status stays fatal.
#[tokio::test(start_paused = true)]
async fn network_failures_are_retried_and_http_statuses_are_not() {
    let (mut session, log) = start(vec![
        ScriptResponse::ump(vec![segment_parts(0, 137, b"A", 0, 4000)]),
        ScriptResponse::failed("request"),
        ScriptResponse::failed("body"),
        ScriptResponse::ump(vec![segment_parts(1, 137, b"B", 4000, 4000)]),
        ScriptResponse::failed("http-status"),
    ]);
    let items = drain(&mut session).await;
    assert_eq!(
        segments(&items).len(),
        2,
        "the segment after two network failures is delivered"
    );
    assert_eq!(requests(&log).len(), 5, "every scripted request was posted");
    assert!(
        matches!(session.terminal_error(), Some(SabrError::Transport(ref message)) if message.starts_with("http-status")),
        "an HTTP status ends the session, got {:?}",
        session.terminal_error()
    );
}

/// The retries are bounded: a connection that keeps failing ends the
/// session after [`MAX_TRANSPORT_RETRIES`] re-posts.
#[tokio::test(start_paused = true)]
async fn network_retries_are_bounded() {
    let mut script = vec![ScriptResponse::ump(vec![segment_parts(
        0, 137, b"A", 0, 4000,
    )])];
    script.extend((0..10).map(|_| ScriptResponse::failed("request")));
    let (mut session, log) = start(script);
    let _ = drain(&mut session).await;
    assert_eq!(
        requests(&log).len(),
        2 + MAX_TRANSPORT_RETRIES as usize,
        "the first request, the failing one and its retries"
    );
    assert!(
        matches!(session.terminal_error(), Some(SabrError::Transport(_))),
        "the session ends as a transport failure, got {:?}",
        session.terminal_error()
    );
}

/// The protobuf carries the decoded token: websafe base64 text (padded or
/// not) decodes to its bytes; text that is not base64 passes through.
#[test]
fn po_token_bytes_decodes_websafe_base64() {
    assert_eq!(super::po_token_bytes("AQID_-8"), vec![1, 2, 3, 255, 239]);
    assert_eq!(super::po_token_bytes("AQID_-8="), vec![1, 2, 3, 255, 239]);
    assert_eq!(super::po_token_bytes("AQID/+8="), vec![1, 2, 3, 255, 239]);
    assert_eq!(
        super::po_token_bytes("not base64!"),
        b"not base64!".to_vec()
    );
}

/// A token source for the web-1 tests: hands out `token` on every mint
/// and counts the mints.
struct CountingSource {
    token: Vec<u8>,
    mints: Arc<std::sync::atomic::AtomicUsize>,
}

impl crate::po_token_refresh::PoTokenSource for CountingSource {
    fn mint(
        &self,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Option<Vec<u8>>> + Send + '_>> {
        self.mints.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Box::pin(async move { Some(self.token.clone()) })
    }
}

fn token_marker(token: &[u8]) -> Vec<u8> {
    let mut marker = vec![0x12, token.len() as u8];
    marker.extend_from_slice(token);
    marker
}

/// web-1: with a token source, a status 3 keeps the answer's media, mints
/// a new token, and a later request carries it; the session goes on.
#[tokio::test]
async fn refused_token_is_reminted_and_the_stream_goes_on() {
    let mut first = protection_part(3, 5);
    first.extend_from_slice(&segment_parts(0, 137, b"ONE", 0, 1000));
    let transport = ScriptedTransport::new(vec![
        ScriptResponse::ump(vec![first]),
        ScriptResponse::ump(vec![segment_parts(1, 137, b"TWO", 1000, 1000)]),
        ScriptResponse::ump(vec![segment_parts(2, 137, b"THREE", 2000, 1000)]),
        ScriptResponse::ump(vec![]),
    ]);
    let log_arc = transport.requests();
    let mints = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let mut input = fake_input();
    input.po_token = Some(b"old-token".to_vec());
    input.po_token_source = Some(Arc::new(CountingSource {
        token: b"new-token".to_vec(),
        mints: Arc::clone(&mints),
    }));
    let mut session = SabrSession::start(input, transport).expect("a valid input starts");
    let items = drain(&mut session).await;
    assert!(
        !matches!(session.terminal_error(), Some(SabrError::Protection { .. })),
        "a refused token is re-minted, not fatal: {:?}",
        session.terminal_error()
    );
    assert!(
        segments(&items).len() >= 2,
        "the media of the refusing answer and later ones are delivered"
    );
    assert_eq!(mints.load(std::sync::atomic::Ordering::SeqCst), 1);
    let log = requests(&log_arc);
    let new_marker = token_marker(b"new-token");
    assert!(
        log.iter().skip(1).any(|entry| entry
            .body
            .windows(new_marker.len())
            .any(|w| w == new_marker)),
        "a request after the refusal carries the new token"
    );
}

/// web-1: status 3 on every answer spends the budget (`max_retries`) and
/// then ends the session with the protection error, as googlevideo does.
#[tokio::test]
async fn repeated_refusals_end_the_session_after_max_retries() {
    let script = (0u8..12)
        .map(|n| {
            let mut answer = protection_part(3, 2);
            answer.extend_from_slice(&segment_parts(n, 137, b"D", i64::from(n) * 1000, 1000));
            ScriptResponse::ump(vec![answer])
        })
        .collect();
    let transport = ScriptedTransport::new(script);
    let mut input = fake_input();
    input.po_token = Some(b"old-token".to_vec());
    input.po_token_source = Some(Arc::new(CountingSource {
        token: b"new-token".to_vec(),
        mints: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
    }));
    let mut session = SabrSession::start(input, transport).expect("a valid input starts");
    drain(&mut session).await;
    assert!(
        matches!(
            session.terminal_error(),
            Some(SabrError::Protection { status: 3, .. })
        ),
        "the budget ends the session: {:?}",
        session.terminal_error()
    );
}
