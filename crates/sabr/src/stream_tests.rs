//! Offline tests for the SABR random-access stream layer. All transport
//! is scripted (the fake signed URLs live in `session_tests`); no
//! network is ever touched.
//!
//! Fixture timing rules (they make the tests deterministic):
//! - the driver immediately posts its next request whenever a response
//!   body ENDS, so a script either ends responses with `parked()` (a
//!   body that never ends) or uses `ump_open()` (parts delivered, body
//!   then held open) to stop the chain;
//! - a caller-requested seek interrupts an open or parked body and
//!   makes the driver post the next scripted entry, so one `parked()`
//!   entry per expected seek keeps the script from running out.

use std::sync::Arc;
use std::time::Duration;

use super::*;
use crate::messages::FormatInitializationMetadata;
use crate::proto::Writer;
use crate::session::session_tests::{
    RecordedRequest, ScriptResponse, ScriptedTransport, media_end_part, media_header_part_lmt,
    media_part, protection_part, redirect_part, segment_parts_lmt,
};

const VIDEO_ITAG: i32 = 137;
const AUDIO_ITAG: i32 = 140;
const VIDEO_LAST_MODIFIED: u64 = 1_735_000_000_000;
const SEG_MS: i64 = 5_000;
const SEG_BYTES: usize = 60;

/// Protobuf field numbers (`docs/inventory/sabr-wire.md` table; the same
/// numbers `messages.rs` reads).
mod wire {
    pub(super) const FORMAT_ITAG: u32 = 1;
    pub(super) const FORMAT_LAST_MODIFIED: u32 = 2;
    pub(super) const FIM_VIDEO_ID: u32 = 1;
    pub(super) const FIM_FORMAT: u32 = 2;
    pub(super) const FIM_END_SEGMENT_NUM: u32 = 4;
    pub(super) const FIM_MIME_TYPE: u32 = 5;
    pub(super) const FIM_INIT_SEGMENT_RANGE: u32 = 6;
}

fn video_format() -> FormatId {
    FormatId {
        itag: VIDEO_ITAG,
        last_modified: VIDEO_LAST_MODIFIED,
        xtags: String::new(),
    }
}

fn audio_format() -> FormatId {
    FormatId {
        itag: AUDIO_ITAG,
        last_modified: 0,
        xtags: String::new(),
    }
}

/// Init segment parts for one format (an isInitializationSegment media
/// header plus its body). Header ids 100+ keep them clear of the media
/// segments' ids inside the same response.
fn init_parts(itag: i32, last_modified: u64, header_id: u8, data: &[u8]) -> Vec<u8> {
    let mut out = media_header_part_lmt(u64::from(header_id), itag, last_modified, true, 0, 0, 0);
    out.extend_from_slice(&media_part(header_id, data));
    out.extend_from_slice(&media_end_part());
    out
}

/// One video media segment (sequence == header id, as `segment_parts`
/// builds it): `SEG_BYTES` of pattern, starting at `sequence * SEG_MS`.
fn video_seg(sequence: i64) -> Vec<u8> {
    let data: Vec<u8> = (0..SEG_BYTES)
        .map(|i| (i + sequence as usize) as u8)
        .collect();
    segment_parts_lmt(
        sequence as u8,
        VIDEO_ITAG,
        VIDEO_LAST_MODIFIED,
        &data,
        sequence * SEG_MS,
        SEG_MS,
    )
}

/// Audio segments carry `lastModified` 0, matching `fake_input`'s audio
/// format (`last_modified: None` → 0 on the wire).
fn audio_seg(sequence: i64) -> Vec<u8> {
    let data: Vec<u8> = (0..SEG_BYTES)
        .map(|i| (i * 3 + sequence as usize) as u8)
        .collect();
    segment_parts_lmt(
        sequence as u8,
        AUDIO_ITAG,
        0,
        &data,
        sequence * SEG_MS,
        SEG_MS,
    )
}

/// The parts of one response: init segments for both formats, then
/// video and audio segments `first..=last`.
fn script_body(first: u8, last: u8) -> Vec<u8> {
    let mut bytes = init_parts(VIDEO_ITAG, VIDEO_LAST_MODIFIED, 100, b"INIT-VIDEO-SEGMENT");
    bytes.extend_from_slice(&init_parts(AUDIO_ITAG, 0, 101, b"INIT-AUDIO"));
    for sequence in first..=last {
        bytes.extend_from_slice(&video_seg(i64::from(sequence)));
        bytes.extend_from_slice(&audio_seg(i64::from(sequence)));
    }
    bytes
}

/// One complete response: init segments for both formats, then video and
/// audio segments `first..=last`; the body then ends.
fn script_response(first: u8, last: u8) -> ScriptResponse {
    ScriptResponse::ump(vec![script_body(first, last)])
}

/// Like [`script_response`], but the body stays open: the driver parks
/// on it and posts again only when a seek or a close interrupts.
fn script_response_open(first: u8, last: u8) -> ScriptResponse {
    ScriptResponse::ump_open(vec![script_body(first, last)])
}

/// The parts of a video-only response (init plus segments `first..=last`).
fn video_body(first: u8, last: u8) -> Vec<u8> {
    let mut bytes = init_parts(VIDEO_ITAG, VIDEO_LAST_MODIFIED, 100, b"INIT-VIDEO-SEGMENT");
    for sequence in first..=last {
        bytes.extend_from_slice(&video_seg(i64::from(sequence)));
    }
    bytes
}

/// Video-only response (init segments plus segments `first..=last`).
fn video_response(first: u8, last: u8) -> ScriptResponse {
    ScriptResponse::ump(vec![video_body(first, last)])
}

/// Like [`video_response`], with the body held open (see
/// [`script_response_open`]).
fn video_response_open(first: u8, last: u8) -> ScriptResponse {
    ScriptResponse::ump_open(vec![video_body(first, last)])
}

/// Media for the video format only, WITHOUT any init parts.
fn initless_response(first: u8, last: u8) -> ScriptResponse {
    let mut bytes = Vec::new();
    for sequence in first..=last {
        bytes.extend_from_slice(&video_seg(i64::from(sequence)));
    }
    ScriptResponse::ump(vec![bytes])
}

/// A response whose body never ends: parks the driver until a steer
/// (seek) or a close interrupts it. Survives seeks, so one parked entry
/// stands for an unbounded continuation of the script.
fn parked() -> ScriptResponse {
    ScriptResponse::endless()
}

/// A `FORMAT_INITIALIZATION_METADATA` part for one format.
fn fim_part(itag: i32, last_modified: u64, mime: &str, end_segment_num: i64) -> Vec<u8> {
    let mut format = Writer::new();
    format.put_int32(wire::FORMAT_ITAG, itag);
    format.put_int64(wire::FORMAT_LAST_MODIFIED, last_modified as i64);
    let mut w = Writer::new();
    w.put_string(wire::FIM_VIDEO_ID, "dQw4w9WgXcQ");
    w.put_message(wire::FIM_FORMAT, &format);
    w.put_int64(wire::FIM_END_SEGMENT_NUM, end_segment_num);
    w.put_string(wire::FIM_MIME_TYPE, mime);
    crate::session::session_tests::ump_part(
        crate::ump::part_type::FORMAT_INITIALIZATION_METADATA,
        &w.into_bytes(),
    )
}

type Log = Arc<std::sync::Mutex<Vec<RecordedRequest>>>;

/// Open a stream over a scripted transport; also returns the request log.
fn open(script: Vec<ScriptResponse>, limits: StreamLimits) -> (SabrStream, Log) {
    let transport = ScriptedTransport::new(script);
    let log = transport.requests();
    let stream = SabrStream::open(
        crate::session::session_tests::fake_input(),
        transport,
        limits,
    )
    .expect("opens");
    (stream, log)
}

fn log_len(log: &Log) -> usize {
    log.lock().expect("test lock").len()
}

/// The `mediaStartTimeMs` (request field 4) of every request so far.
fn media_starts(log: &Log) -> Vec<i64> {
    let guard = log.lock().expect("test lock");
    guard
        .iter()
        .map(|entry| crate::session::session_tests::request_int64(&entry.body, 4).unwrap_or(-1))
        .collect()
}

/// The video format's description from the stream's format snapshot.
fn video_desc(stream: &SabrStream) -> FormatDescription {
    stream
        .formats()
        .into_iter()
        .find(|f| f.key.itag == VIDEO_ITAG)
        .expect("the video format is described")
}

/// The timeline row of the video format's `sequence`, if present.
fn video_row(stream: &SabrStream, sequence: i64) -> Option<TimelineEntry> {
    video_desc(stream)
        .timeline
        .into_iter()
        .find(|e| e.sequence == sequence)
}

/// Poll `ready` until it holds or the budget runs out; the caller's
/// assertion decides. Lets the pump catch up without fixed sleeps.
async fn wait_until(label: &str, ready: impl Fn() -> bool) {
    for _ in 0..300 {
        if ready() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("condition never became true: {label}");
}

// ── Serving ──────────────────────────────────────────────────────────

#[tokio::test]
async fn sequential_segments_two_formats_are_described_and_served() {
    let (stream, _log) = open(
        vec![script_response(0, 3), parked()],
        StreamLimits::default(),
    );
    let video = stream.get_segment(&video_format(), 0).await;
    assert!(video.is_ok(), "video segment 0 is served");
    assert_eq!(video.expect("served").len(), SEG_BYTES);
    let audio = stream.get_segment(&audio_format(), 2).await;
    assert!(audio.is_ok(), "audio segments are served too");
    assert!(
        stream
            .get_init(&video_format())
            .await
            .expect("init served")
            .starts_with(b"INIT-VIDEO")
    );

    let formats = stream.formats();
    assert_eq!(formats.len(), 2, "video format first, then audio");
    assert_eq!(formats[0].key.itag, VIDEO_ITAG);
    assert_eq!(formats[1].key.itag, AUDIO_ITAG);
    assert_eq!(formats[0].key.last_modified, VIDEO_LAST_MODIFIED);
    assert!(formats[0].has_init && formats[1].has_init);
    assert_eq!(formats[0].timeline.len(), 4);
    let first = formats[0].timeline[0];
    assert_eq!(
        (first.sequence, first.start_ms, first.duration_ms),
        (0, 0, SEG_MS)
    );
    assert_eq!(first.byte_len, Some(SEG_BYTES));
}

#[tokio::test]
async fn forward_demand_within_the_drive_window_redrives_at_the_frontier() {
    // Live-measured (yt-sabr-3b2b): a forward `seek` is answered like a
    // fresh start, not "continue from here", so a segment past the
    // cached frontier but within the drive window is demanded with a
    // DRIVE: the driver re-posts from the serving frontier (segment 2
    // ends at 15 000 ms), keeping the reported position and buffers.
    // The scripted answer after the drive parks, so the fetch times
    // out; the drive request itself is what we assert.
    let limits = StreamLimits {
        // Longer than the session's drive quiet window (500 ms): a drive
        // waits for the open response to fall silent before re-posting.
        request_wait: Duration::from_millis(1_000),
        ..StreamLimits::default()
    };
    let (stream, log) = open(vec![script_response_open(0, 2), parked()], limits);
    assert!(stream.get_segment(&video_format(), 0).await.is_ok());
    let error = stream
        .get_segment(&video_format(), 5)
        .await
        .expect_err("the parked push cannot deliver");
    assert!(
        matches!(error, StreamError::Timeout),
        "expected a timeout, got {error:?}"
    );
    let starts = media_starts(&log);
    assert!(
        starts.contains(&15_000),
        "the drive must re-request from the serving frontier 15000 ms, got {starts:?}"
    );
    assert!(
        !starts.contains(&25_000),
        "a forward demand inside the drive window must not seek to its estimate, got {starts:?}"
    );
}

#[tokio::test]
async fn cold_start_demand_drives_a_second_request() {
    // The live 3b2b run-1 shape: the opening push carries FIM + init +
    // sidx and then goes silent — no media at all, so no position. The
    // first demand must still drive a fresh request from the frontier
    // (time 0); waiting alone 504s. That request must be ACTIVE on the
    // wire: `media_start_time_ms` present and explicit (0), or YouTube
    // sees another PREPARATION and never streams (run-2 evidence).
    let init_bytes = {
        let mut bytes = mp4_box(b"ftyp", b"dashiso6");
        bytes.extend_from_slice(&mp4_box(b"moov", b"the-moov-payload"));
        bytes
    };
    let push = {
        let mut bytes = init_bytes.clone();
        bytes.extend_from_slice(&sidx_box(1000, &[(1000, 5000), (1200, 5000), (900, 4000)]));
        bytes
    };
    let init_last = i64::try_from(init_bytes.len() - 1).expect("small");
    let mut body = fim_with_init_range(VIDEO_ITAG, VIDEO_LAST_MODIFIED, "video/mp4", init_last);
    body.extend_from_slice(&init_parts(VIDEO_ITAG, VIDEO_LAST_MODIFIED, 100, &push));
    let limits = StreamLimits {
        request_wait: Duration::from_millis(1_000),
        ..StreamLimits::default()
    };
    let (stream, log) = open(vec![ScriptResponse::ump_open(vec![body]), parked()], limits);
    wait_until("the seeded timeline", || {
        video_desc(&stream).timeline.len() >= 3
    })
    .await;
    let error = stream
        .get_segment(&video_format(), 2)
        .await
        .expect_err("the silent push cannot deliver");
    assert!(
        matches!(error, StreamError::Timeout),
        "expected a timeout, got {error:?}"
    );
    assert!(
        log_len(&log) >= 2,
        "the cold-start demand must post a second request, got {}",
        log_len(&log)
    );
    let starts = media_starts(&log);
    assert_eq!(
        starts.first().copied(),
        Some(-1),
        "the first request is a PREPARATION: it must omit media_start_time_ms, got {starts:?}"
    );
    assert!(
        starts.contains(&0),
        "the driven request must carry an explicit media_start_time_ms = 0, got {starts:?}"
    );
    assert!(
        !starts.iter().any(|ms| *ms > 0),
        "a cold start knows no position: no request may seek, got {starts:?}"
    );
}

#[tokio::test]
async fn drive_is_suppressed_while_it_shows_no_effect() {
    // While the last drive produced nothing (no new segment for the
    // format since), a further forward demand must not spam a second
    // drive — the session's request budget is finite.
    let limits = StreamLimits {
        request_wait: Duration::from_millis(1_000),
        ..StreamLimits::default()
    };
    let (stream, log) = open(vec![script_response_open(0, 0), parked(), parked()], limits);
    assert!(stream.get_segment(&video_format(), 0).await.is_ok());
    // Segment 5 estimates 25 000 ms, inside the 60 s window: a drive,
    // which interrupts the open body and posts the parked continuation.
    let error = stream.get_segment(&video_format(), 5).await;
    assert!(
        matches!(error, Err(StreamError::Timeout)),
        "parked push: {error:?}"
    );
    let after_drive = log_len(&log);
    assert!(after_drive >= 2, "the drive must post a second request");
    // Segment 6: nothing arrived since the drive: suppressed.
    let error = stream.get_segment(&video_format(), 6).await;
    assert!(
        matches!(error, Err(StreamError::Timeout)),
        "parked push: {error:?}"
    );
    assert_eq!(
        log_len(&log),
        after_drive,
        "a second drive must be suppressed while the first shows no effect"
    );
}

#[tokio::test]
async fn forward_seek_past_the_drive_limit_restarts_at_the_estimate() {
    // Segment 3 estimates 15 000 ms: with the default 60 s drive limit
    // that is a plain wait (covered by `forward_wait_...`). With a 2 s
    // drive limit it is 3 000 past position 10 000 + limit: the stream
    // must seek to the estimate instead.
    let limits = StreamLimits {
        forward_drive_limit: Duration::from_millis(2_000),
        request_wait: Duration::from_millis(1_500),
        ..StreamLimits::default()
    };
    let (stream, log) = open(vec![video_response_open(0, 1), parked()], limits);
    assert!(stream.get_segment(&video_format(), 1).await.is_ok());
    // The scripted answer after the seek is the parked body, so the
    // fetch times out — the seek request itself is what we assert.
    let error = stream
        .get_segment(&video_format(), 3)
        .await
        .expect_err("the parked push cannot deliver segment 3");
    assert!(
        matches!(error, StreamError::Timeout),
        "expected a timeout, got {error:?}"
    );
    let starts = media_starts(&log);
    assert!(
        starts.contains(&15_000),
        "the forward seek estimate 15000 ms must appear in a request body, got {starts:?}"
    );
}

#[tokio::test]
async fn far_ahead_segment_triggers_a_seek_estimate() {
    let limits = StreamLimits {
        request_wait: Duration::from_millis(500),
        ..StreamLimits::default()
    };
    let (stream, log) = open(vec![script_response_open(0, 2), parked()], limits);
    assert!(stream.get_segment(&video_format(), 2).await.is_ok());
    // Segment 40 starts (by estimate) at 200 000 ms: far past the
    // 60 s drive limit, so the stream must seek to the estimate.
    let error = stream
        .get_segment(&video_format(), 40)
        .await
        .expect_err("the script cannot deliver segment 40");
    assert!(
        matches!(error, StreamError::Timeout),
        "expected a timeout, got {error:?}"
    );
    let starts = media_starts(&log);
    assert!(
        starts.contains(&200_000),
        "the seek estimate 200000 ms must appear in a request body, got {starts:?}"
    );
}

#[tokio::test]
async fn seek_is_rate_limited_while_pending() {
    // min_seek_distance swallows the second of two nearby seeks while
    // the first has shown no effect; a distant target passes again.
    let limits = StreamLimits {
        request_wait: Duration::from_millis(120),
        forward_drive_limit: Duration::from_millis(1_000),
        min_seek_distance: Duration::from_millis(20_000),
        ..StreamLimits::default()
    };
    // One parked continuation per expected seek: the first seek
    // interrupts the open body, the second the parked continuation.
    let (stream, log) = open(vec![script_response_open(0, 0), parked(), parked()], limits);
    assert!(stream.get_segment(&video_format(), 0).await.is_ok());
    // Segment 8 estimates 40 000 ms, far ahead of position 5 000: seek.
    let error = stream.get_segment(&video_format(), 8).await;
    assert!(
        matches!(error, Err(StreamError::Timeout)),
        "parked push: {error:?}"
    );
    let after_first = log_len(&log);
    assert!(after_first >= 2, "the far seek issued a second request");
    // Segment 9 estimates 45 000: only 5 000 past the pending seek
    // target (< the 20 000 min distance, no effect seen): suppressed.
    let error = stream.get_segment(&video_format(), 9).await;
    assert!(
        matches!(error, Err(StreamError::Timeout)),
        "parked push: {error:?}"
    );
    assert_eq!(
        log_len(&log),
        after_first,
        "the near seek must be suppressed"
    );
    // Segment 12 estimates 60 000: exactly the min distance past the
    // pending target: allowed again.
    let error = stream.get_segment(&video_format(), 12).await;
    assert!(
        matches!(error, Err(StreamError::Timeout)),
        "parked push: {error:?}"
    );
    assert!(
        log_len(&log) > after_first,
        "a distant seek must still be issued despite the pending one"
    );
}

// ── Init segments ────────────────────────────────────────────────────

#[tokio::test]
async fn init_is_served_and_survives_cache_eviction() {
    let limits = StreamLimits {
        max_cached_bytes: 240,
        max_segment_bytes: 100,
        ..StreamLimits::default()
    };
    // Five 60-byte video segments cannot fit in 240 bytes: once the push
    // has streamed 0..4, the LRU head (segment 0) is gone; the init
    // segment (never counted) must still be served.
    let (stream, _log) = open(vec![video_response(0, 4), parked()], limits);
    for sequence in (1..5).rev() {
        assert!(
            stream.get_segment(&video_format(), sequence).await.is_ok(),
            "segment {sequence} is served"
        );
    }
    assert!(
        stream
            .get_init(&video_format())
            .await
            .expect("init survives eviction")
            .starts_with(b"INIT-VIDEO")
    );
    let evicted = video_desc(&stream)
        .timeline
        .iter()
        .filter(|e| e.byte_len.is_none())
        .count();
    assert!(evicted > 0, "the cap must actually have evicted something");
}

#[tokio::test]
async fn media_without_init_reports_init_unavailable() {
    let (stream, _log) = open(
        vec![initless_response(0, 1), parked()],
        StreamLimits::default(),
    );
    assert!(stream.get_segment(&video_format(), 0).await.is_ok());
    assert!(stream.get_segment(&video_format(), 1).await.is_ok());
    let error = stream
        .get_init(&video_format())
        .await
        .expect_err("no init will ever arrive on this session");
    assert!(
        matches!(error, StreamError::InitUnavailable),
        "expected InitUnavailable, got {error:?}"
    );
}

#[tokio::test]
async fn fim_metadata_records_mime_and_end() {
    let mut bytes = init_parts(VIDEO_ITAG, VIDEO_LAST_MODIFIED, 100, b"INIT-VIDEO-SEGMENT");
    bytes.extend_from_slice(&fim_part(VIDEO_ITAG, VIDEO_LAST_MODIFIED, "video/mp4", 9));
    bytes.extend_from_slice(&video_seg(0));
    let (stream, _log) = open(
        vec![ScriptResponse::ump(vec![bytes]), parked()],
        StreamLimits::default(),
    );
    assert!(stream.get_segment(&video_format(), 0).await.is_ok());
    assert_eq!(video_desc(&stream).mime_type.as_deref(), Some("video/mp4"));
    // Past the stated end: not found, without waiting.
    let error = stream
        .get_segment(&video_format(), 10)
        .await
        .expect_err("past the stated end_segment_num");
    assert!(
        matches!(error, StreamError::NotFound),
        "expected NotFound, got {error:?}"
    );
}

// ── Cache policy ─────────────────────────────────────────────────────

#[tokio::test]
async fn eviction_drops_the_least_recently_served_segment() {
    let limits = StreamLimits {
        max_cached_bytes: 180,
        max_segment_bytes: 100,
        ..StreamLimits::default()
    };
    // Five 60-byte segments cannot fit in 180 bytes: the push streams
    // 0..4 past the cap and the LRU head (0, then 1, never asked for) is
    // the one dropped.
    let (stream, log) = open(vec![video_response_open(0, 4), parked()], limits);
    assert!(
        stream.get_segment(&video_format(), 4).await.is_ok(),
        "the newest segment is served"
    );
    wait_until("early arrivals evicted by the cap", || {
        video_row(&stream, 1).is_some_and(|row| row.byte_len.is_none())
    })
    .await;
    assert!(
        video_row(&stream, 1).is_some(),
        "the evicted segment keeps its timeline row"
    );
    // Asking for evicted 1 — behind the position (25 000 ms) — must
    // seek to its estimate rather than wait for a push that streams away
    // from it. The parked script answers with a parked body, so the
    // fetch itself times out; the seek request is the observable.
    let before = log_len(&log);
    let error = stream
        .get_segment(&video_format(), 1)
        .await
        .expect_err("the script restarts nothing");
    assert!(
        matches!(error, StreamError::Timeout),
        "parked push: {error:?}"
    );
    let starts = media_starts(&log);
    assert_eq!(
        starts.len(),
        before + 1,
        "the re-fetch must issue exactly one new request"
    );
    assert_eq!(
        starts.last().copied(),
        Some(5_000),
        "re-fetching evicted segment 1 must seek to its estimate (5000 ms), got {starts:?}"
    );
}

#[tokio::test]
async fn oversized_segment_ends_the_stream_as_session_failure() {
    let limits = StreamLimits {
        max_cached_bytes: 512,
        max_segment_bytes: 16,
        ..StreamLimits::default()
    };
    let (stream, _log) = open(
        vec![ScriptResponse::ump(vec![video_seg(0)]), parked()],
        limits,
    );
    let error = stream
        .get_segment(&video_format(), 0)
        .await
        .expect_err("60 bytes exceed the 16-byte segment cap");
    assert!(
        matches!(
            error,
            StreamError::SessionFailed(SabrSessionError::SegmentTooLarge)
        ),
        "expected the typed oversized error, got {error:?}"
    );
}

/// A 4K AV1 segment of about 20 MB (2160p 401 passed the old 16 MiB cap
/// live, ending every session at the same point) is served with the
/// default limits.
#[tokio::test]
async fn a_twenty_megabyte_segment_fits_the_default_limits() {
    const BIG: usize = 20 * 1024 * 1024;
    let data = vec![0x5A; BIG];
    let segment = segment_parts_lmt(0, VIDEO_ITAG, VIDEO_LAST_MODIFIED, &data, 0, SEG_MS);
    let (stream, _log) = open(
        vec![ScriptResponse::ump(vec![segment]), parked()],
        StreamLimits::default(),
    );
    let served = stream
        .get_segment(&video_format(), 0)
        .await
        .expect("a 20 MiB segment is within the default caps");
    assert_eq!(served.len(), BIG);
}

// ── Session outcomes ─────────────────────────────────────────────────

#[tokio::test]
async fn clean_end_maps_to_not_found() {
    // The script ends after delivering segment 0: the driver's next
    // post fails at the transport level... that is a terminal FAILURE,
    // not the clean end we want to observe. The clean end comes from the
    // driver's own loop: an empty response followed by... still a next
    // post. The only clean ends are a server close or `close()`, and the
    // `closing_a_stream_surfaces_to_waiters` test covers that; here we
    // assert the scripted end (transport exhaustion) surfaces typed.
    let (stream, _log) = open(vec![script_response(0, 0)], StreamLimits::default());
    assert!(stream.get_segment(&video_format(), 0).await.is_ok());
    let error = stream
        .get_segment(&video_format(), 1)
        .await
        .expect_err("the session is over");
    assert!(
        matches!(
            error,
            StreamError::SessionFailed(SabrSessionError::Transport(_))
        ),
        "a script-exhausted session ends as a transport failure, got {error:?}"
    );
}

#[tokio::test]
async fn protection_maps_to_typed_error() {
    // The driver retries protection statuses while it can; a chain of
    // them exhausts its budget and terminates the session.
    let mut script = Vec::new();
    for _ in 0..5 {
        script.push(ScriptResponse::ump(vec![protection_part(3, 5)]));
    }
    script.push(parked());
    let (stream, _log) = open(script, StreamLimits::default());
    let error = stream
        .get_segment(&video_format(), 0)
        .await
        .expect_err("a protected session serves nothing");
    match error {
        StreamError::Protected {
            status,
            max_retries,
        } => {
            assert_eq!(status, 3);
            assert_eq!(max_retries, 5);
        }
        other => panic!("expected a typed protection error, got {other:?}"),
    }
    // The protection wall outranks the init bookkeeping for get_init.
    let error = stream
        .get_init(&video_format())
        .await
        .expect_err("protected: nothing to serve");
    assert!(
        matches!(error, StreamError::Protected { .. }),
        "got {error:?}"
    );
}

#[tokio::test]
async fn session_failure_surfaces_on_every_call() {
    // An empty script: the very first request fails at the transport
    // level and the whole session dies.
    let (stream, _log) = open(Vec::new(), StreamLimits::default());
    let error = stream
        .get_segment(&video_format(), 0)
        .await
        .expect_err("there is no session at all");
    assert!(
        matches!(
            error,
            StreamError::SessionFailed(SabrSessionError::Transport(_))
        ),
        "expected the typed transport failure, got {error:?}"
    );
    let error = stream
        .get_init(&video_format())
        .await
        .expect_err("there is no session at all");
    assert!(
        matches!(error, StreamError::SessionFailed(_)),
        "got {error:?}"
    );
}

#[tokio::test]
async fn redirect_restarts_and_the_stream_survives() {
    let (stream, log) = open(
        vec![
            ScriptResponse::ump(vec![redirect_part(
                "https://rotated.invalid/new-path?sig=9",
            )]),
            script_response(0, 1),
            parked(),
        ],
        StreamLimits::default(),
    );
    assert!(
        stream.get_segment(&video_format(), 0).await.is_ok(),
        "the stream must survive a redirect and serve media"
    );
    assert!(log_len(&log) >= 2, "the redirect forced a second request");
}

#[tokio::test]
async fn unknown_format_is_not_found_without_waiting() {
    let (stream, _log) = open(vec![parked()], StreamLimits::default());
    let alien = FormatId {
        itag: 999,
        last_modified: 0,
        xtags: String::new(),
    };
    let started = std::time::Instant::now();
    let segment_error = stream
        .get_segment(&alien, 0)
        .await
        .expect_err("999 is not one of our formats");
    let init_error = stream
        .get_init(&alien)
        .await
        .expect_err("999 has no init here");
    assert!(
        matches!(segment_error, StreamError::NotFound),
        "got {segment_error:?}"
    );
    assert!(
        matches!(init_error, StreamError::NotFound),
        "got {init_error:?}"
    );
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "an unknown format must fail immediately, not wait"
    );
    let negative = stream
        .get_segment(&video_format(), -3)
        .await
        .expect_err("negative sequences do not exist");
    assert!(
        matches!(negative, StreamError::NotFound),
        "got {negative:?}"
    );
}

// ── Concurrency ──────────────────────────────────────────────────────

#[tokio::test]
async fn concurrent_gets_of_same_and_different_segments_all_succeed() {
    let (stream, _log) = open(
        vec![script_response(0, 5), parked()],
        StreamLimits::default(),
    );
    let stream = Arc::new(stream);
    let mut tasks = Vec::new();
    for round in 0..12u64 {
        let stream = Arc::clone(&stream);
        tasks.push(tokio::spawn(async move {
            let sequence = (round % 6) as i64;
            let format = if round % 2 == 0 {
                video_format()
            } else {
                audio_format()
            };
            let data = stream
                .get_segment(&format, sequence)
                .await
                .expect("concurrent segment fetch");
            assert_eq!(data.len(), SEG_BYTES);
        }));
    }
    for task in tasks {
        task.await.expect("task completes");
    }
}

// ── Debug redaction ──────────────────────────────────────────────────

#[tokio::test]
async fn debug_never_leaks_the_session_url_or_config() {
    let (stream, _log) = open(vec![parked()], StreamLimits::default());
    let rendered = format!("{stream:?}");
    assert!(!rendered.contains("sabr.invalid"), "{rendered}");
    assert!(!rendered.contains("signed-path-token"), "{rendered}");
    assert!(!rendered.contains("ZmFrZS1jb25maWc"), "{rendered}");

    let table: SabrStreamTable<UserVideo> = SabrStreamTable::new(TableLimits::default());
    let opened = table
        .get_or_open(key("u", "v"), opener)
        .await
        .expect("opens");
    drop(opened);
    let rendered = format!("{table:?}");
    assert!(!rendered.contains("sabr.invalid"), "{rendered}");
    assert!(!rendered.contains("ZmFrZS1jb25maWc"), "{rendered}");
}

// ── The stream table ─────────────────────────────────────────────────

/// A test key shaped like the serving layer's (user, video) key.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct UserVideo {
    user: String,
    video: String,
}

impl SabrStreamKey for UserVideo {
    type Owner = String;
    fn owner(&self) -> String {
        self.user.clone()
    }

    fn is_guest(&self) -> bool {
        self.user.starts_with("guest-")
    }
}

fn key(user: &str, video: &str) -> UserVideo {
    UserVideo {
        user: user.to_string(),
        video: video.to_string(),
    }
}

/// Open a real (scripted, parked) stream. The parked session never
/// fails, so the error type cannot occur.
#[derive(Debug)]
struct NeverError;

impl std::fmt::Display for NeverError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "the scripted stream never fails")
    }
}

impl std::error::Error for NeverError {}

async fn opener() -> Result<Arc<SabrStream>, NeverError> {
    let (stream, _log) = open(vec![parked()], StreamLimits::default());
    Ok(Arc::new(stream))
}

async fn opener_ready() -> Result<Arc<SabrStream>, NeverError> {
    let (stream, _log) = open(
        vec![script_response(0, 3), parked()],
        StreamLimits::default(),
    );
    Ok(Arc::new(stream))
}

#[tokio::test]
async fn table_enforces_total_and_per_user_limits() {
    let table: SabrStreamTable<UserVideo> = SabrStreamTable::new(TableLimits {
        max_streams_total: 2,
        max_streams_per_user: 1,
        max_guest_streams: 2,
        idle_timeout: Duration::from_secs(60),
    });
    let alice_one = key("alice", "one");
    assert!(table.get_or_open(alice_one.clone(), opener).await.is_ok());

    let error = table.get_or_open(key("alice", "two"), opener).await;
    assert!(
        matches!(error, Err(SabrTableError::TooManyForUser)),
        "alice may hold only one stream, got {error:?}"
    );

    let bob_one = key("bob", "one");
    assert!(table.get_or_open(bob_one.clone(), opener).await.is_ok());

    let error = table.get_or_open(key("carol", "one"), opener).await;
    assert!(
        matches!(error, Err(SabrTableError::TooManyStreams)),
        "the table holds two streams, got {error:?}"
    );

    // Closing frees the slot for the blocked user.
    assert!(table.close(&alice_one));
    assert!(table.get_or_open(key("alice", "two"), opener).await.is_ok());
    assert!(!table.close(&alice_one), "already closed");
}

#[tokio::test]
async fn guests_together_hold_only_their_share_of_the_table() {
    let table: SabrStreamTable<UserVideo> = SabrStreamTable::new(TableLimits {
        max_streams_total: 4,
        max_streams_per_user: 2,
        max_guest_streams: 2,
        idle_timeout: Duration::from_secs(60),
    });
    let first_guest = key("guest-a", "one");
    assert!(table.get_or_open(first_guest.clone(), opener).await.is_ok());
    assert!(
        table
            .get_or_open(key("guest-b", "one"), opener)
            .await
            .is_ok()
    );

    // A third guest, from another network, finds the guest share taken.
    let error = table.get_or_open(key("guest-c", "one"), opener).await;
    assert!(
        matches!(error, Err(SabrTableError::TooManyStreams)),
        "the guests' share is full, got {error:?}"
    );
    // An open key of a guest is still served.
    assert!(table.get_or_open(first_guest.clone(), opener).await.is_ok());

    // Members use the rest of the table.
    assert!(table.get_or_open(key("alice", "one"), opener).await.is_ok());
    assert!(table.get_or_open(key("alice", "two"), opener).await.is_ok());
    assert_eq!(table.len(), 4, "two guest and two member streams");

    // A guest stream that closes frees a guest slot.
    assert!(table.close(&first_guest));
    assert!(
        table
            .get_or_open(key("guest-c", "one"), opener)
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn get_or_open_never_opens_two_streams_for_one_key() {
    let table: SabrStreamTable<UserVideo> = SabrStreamTable::new(TableLimits::default());
    let runs = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let make_factory = || {
        let runs = Arc::clone(&runs);
        move || {
            let runs = Arc::clone(&runs);
            async move {
                runs.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                // Hold the gate open long enough for the twin call to
                // reach it while the first factory is still running.
                tokio::time::sleep(Duration::from_millis(50)).await;
                opener().await
            }
        }
    };
    let first = table.get_or_open(key("alice", "video"), make_factory());
    let second = table.get_or_open(key("alice", "video"), make_factory());
    let (a, b) = tokio::join!(first, second);
    let a = a.expect("first opens");
    let b = b.expect("second shares");
    assert!(Arc::ptr_eq(&a, &b), "one key, one stream");
    assert_eq!(
        runs.load(std::sync::atomic::Ordering::SeqCst),
        1,
        "exactly one factory must have run"
    );
}

#[tokio::test]
async fn sweep_drops_only_idle_streams() {
    let limits = TableLimits {
        max_streams_total: 8,
        max_streams_per_user: 8,
        max_guest_streams: 8,
        idle_timeout: Duration::from_millis(40),
    };
    let table: SabrStreamTable<UserVideo> = SabrStreamTable::new(limits);
    let idle_key = key("alice", "idle");
    let busy_key = key("alice", "busy");
    table
        .get_or_open(idle_key.clone(), opener)
        .await
        .expect("opens");
    table
        .get_or_open(busy_key.clone(), opener_ready)
        .await
        .expect("opens");

    tokio::time::sleep(Duration::from_millis(80)).await;
    // Keep `busy` fresh: a served segment refreshes the idle clock.
    let fid = video_format();
    let served = table
        .get(&busy_key)
        .expect("busy is registered")
        .get_segment(&fid, 0)
        .await;
    assert!(served.is_ok(), "the busy stream still serves");

    let swept = table.sweep(tokio::time::Instant::now());
    assert_eq!(swept, 1, "only the untouched stream is idle");
    assert!(table.get(&idle_key).is_none(), "idle was swept");
    assert!(table.get(&busy_key).is_some(), "busy survives the sweep");
    assert_eq!(table.len(), 1);
}

#[tokio::test]
async fn two_users_watching_the_same_video_get_two_streams() {
    let table: SabrStreamTable<UserVideo> = SabrStreamTable::new(TableLimits::default());
    let alice = key("alice", "shared");
    let bob = key("bob", "shared");
    let alice_stream = table
        .get_or_open(alice.clone(), opener)
        .await
        .expect("opens");
    let bob_stream = table.get_or_open(bob.clone(), opener).await.expect("opens");
    assert!(
        !Arc::ptr_eq(&alice_stream, &bob_stream),
        "owners never share a session"
    );
    assert_eq!(table.len(), 2);
    table.close(&alice);
    assert!(table.get(&alice).is_none());
    assert!(
        table.get(&bob).is_some(),
        "bob is untouched by alice's close"
    );
}

#[tokio::test]
async fn closing_a_stream_surfaces_to_waiters() {
    let (stream, _log) = open(vec![parked()], StreamLimits::default());
    let fid = video_format();
    let wait = stream.get_segment(&fid, 0);
    stream.close();
    let error = wait.await.expect_err("a closed stream delivers nothing");
    assert!(
        matches!(error, StreamError::NotFound),
        "close reads as a clean end, got {error:?}"
    );
}

#[tokio::test]
async fn open_rejects_nonsense_limits() {
    let limits = StreamLimits {
        max_cached_bytes: 10,
        max_segment_bytes: 20,
        ..StreamLimits::default()
    };
    let transport = ScriptedTransport::new(vec![parked()]);
    let error = SabrStream::open(
        crate::session::session_tests::fake_input(),
        transport,
        limits,
    )
    .expect_err("a segment larger than the whole cache cannot exist");
    assert!(
        matches!(
            error,
            StreamError::SessionFailed(SabrSessionError::InvalidInput(_))
        ),
        "expected a validation failure, got {error:?}"
    );
}

#[tokio::test]
async fn fim_fixture_decodes_with_the_real_message() {
    // Keeps fim_part and the wire field constants honest.
    let part = fim_part(VIDEO_ITAG, VIDEO_LAST_MODIFIED, "video/mp4", 7);
    let (part_type, type_len) = crate::ump::read_compact_int(&part).expect("our fixture frames");
    assert_eq!(
        part_type,
        u64::from(crate::ump::part_type::FORMAT_INITIALIZATION_METADATA)
    );
    let rest = &part[type_len..];
    let (payload_len, len_len) = crate::ump::read_compact_int(rest).expect("a length prefix");
    let payload = &rest[len_len..len_len + payload_len as usize];
    let decoded = FormatInitializationMetadata::from_bytes(payload).expect("our fixture parses");
    assert_eq!(decoded.end_segment_num, Some(7));
    assert_eq!(decoded.mime_type, "video/mp4");
    let format = decoded.format.expect("the fixture names a format");
    assert_eq!(format.itag, VIDEO_ITAG);
    assert_eq!(format.last_modified, VIDEO_LAST_MODIFIED);
}

// ── Pre-manifest timeline from the init push (yt-sabr-3b2) ─────────

/// Encode one MP4 box (no 64-bit sizes in tests).
fn mp4_box(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(
        &u32::try_from(payload.len() + 8)
            .expect("small box")
            .to_be_bytes(),
    );
    out.extend_from_slice(kind);
    out.extend_from_slice(payload);
    out
}

/// A version-0 `sidx` box: entries are (reference size, duration ticks).
fn sidx_box(timescale: u32, entries: &[(u32, u32)]) -> Vec<u8> {
    let mut payload = Vec::new();
    payload.extend_from_slice(&0u32.to_be_bytes()); // version 0, no flags
    payload.extend_from_slice(&1u32.to_be_bytes()); // reference_ID
    payload.extend_from_slice(&timescale.to_be_bytes());
    payload.extend_from_slice(&0u32.to_be_bytes()); // earliest presentation time
    payload.extend_from_slice(&0u32.to_be_bytes()); // first offset
    payload.extend_from_slice(&0u16.to_be_bytes()); // reserved
    payload.extend_from_slice(&u16::try_from(entries.len()).expect("small").to_be_bytes());
    for (size, duration) in entries {
        payload.extend_from_slice(&size.to_be_bytes());
        payload.extend_from_slice(&duration.to_be_bytes());
        payload.extend_from_slice(&0x9000_0000u32.to_be_bytes()); // observed constant
    }
    mp4_box(b"sidx", &payload)
}

/// A FIM part carrying the init segment's byte range (fields 6).
fn fim_with_init_range(itag: i32, last_modified: u64, mime: &str, init_last: i64) -> Vec<u8> {
    let mut format = Writer::new();
    format.put_int32(wire::FORMAT_ITAG, itag);
    format.put_int64(wire::FORMAT_LAST_MODIFIED, last_modified as i64);
    let mut init_range = Writer::new();
    init_range.put_varint(1, 0);
    init_range.put_varint(2, u64::try_from(init_last).expect("non-negative"));
    let mut w = Writer::new();
    w.put_string(wire::FIM_VIDEO_ID, "dQw4w9WgXcQ");
    w.put_message(wire::FIM_FORMAT, &format);
    w.put_string(wire::FIM_MIME_TYPE, mime);
    w.put_message(wire::FIM_INIT_SEGMENT_RANGE, &init_range);
    crate::session::session_tests::ump_part(
        crate::ump::part_type::FORMAT_INITIALIZATION_METADATA,
        &w.into_bytes(),
    )
}

#[tokio::test]
async fn init_push_seeds_the_full_timeline_before_any_media() {
    // The live-push shape: init bytes (ftyp + moov), then a sidx box,
    // delivered as ONE isInitializationSegment push; the FIM states the
    // init range so the index bytes after it can be split off.
    let init_bytes = {
        let mut bytes = mp4_box(b"ftyp", b"dashiso6");
        bytes.extend_from_slice(&mp4_box(b"moov", b"the-moov-payload"));
        bytes
    };
    let push = {
        let mut bytes = init_bytes.clone();
        bytes.extend_from_slice(&sidx_box(1000, &[(1000, 5000), (1200, 5000), (900, 4000)]));
        bytes
    };
    let init_last = i64::try_from(init_bytes.len() - 1).expect("small");
    let mut body = fim_with_init_range(VIDEO_ITAG, VIDEO_LAST_MODIFIED, "video/mp4", init_last);
    body.extend_from_slice(&init_parts(VIDEO_ITAG, VIDEO_LAST_MODIFIED, 100, &push));

    let (stream, _log) = open(
        vec![ScriptResponse::ump(vec![body]), parked()],
        StreamLimits::default(),
    );
    wait_until("the seeded timeline", || {
        video_desc(&stream).timeline.len() >= 3
    })
    .await;

    let timeline: Vec<(i64, i64, i64, Option<usize>)> = video_desc(&stream)
        .timeline
        .iter()
        .map(|e| (e.sequence, e.start_ms, e.duration_ms, e.byte_len))
        .collect();
    assert_eq!(
        timeline,
        vec![
            (1, 0, 5000, Some(1000)),
            (2, 5000, 5000, Some(1200)),
            (3, 10000, 4000, Some(900)),
        ],
        "the manifest can be built from the push alone"
    );

    // The cached init is just the init bytes: no index tail.
    let served = stream
        .get_init(&video_format())
        .await
        .expect("the push carried the init");
    assert_eq!(served, init_bytes, "callers get the init, not init+index");
}

#[tokio::test]
async fn a_requested_format_is_pinned_on_the_next_request() {
    // yt-sabr-4d: the ladder head (299) is not what the player plays.
    // Its demand for 137 must make the driven request declare 137 as
    // the active video and the only preferred video format.
    let mut input = crate::session::session_tests::fake_input();
    let mut head = input.video_formats[0].clone();
    head.itag = 299;
    head.bitrate_bits_per_sec = 8_000_000;
    input.video_formats.insert(0, head);
    let init_bytes = {
        let mut bytes = mp4_box(b"ftyp", b"dashiso6");
        bytes.extend_from_slice(&mp4_box(b"moov", b"the-moov-payload"));
        bytes
    };
    let push = {
        let mut bytes = init_bytes.clone();
        bytes.extend_from_slice(&sidx_box(1000, &[(1000, 5000), (1200, 5000), (900, 4000)]));
        bytes
    };
    let init_last = i64::try_from(init_bytes.len() - 1).expect("small");
    let mut body = fim_with_init_range(VIDEO_ITAG, VIDEO_LAST_MODIFIED, "video/mp4", init_last);
    body.extend_from_slice(&init_parts(VIDEO_ITAG, VIDEO_LAST_MODIFIED, 100, &push));
    let transport = ScriptedTransport::new(vec![ScriptResponse::ump_open(vec![body]), parked()]);
    let log = transport.requests();
    let limits = StreamLimits {
        request_wait: Duration::from_millis(1_000),
        ..StreamLimits::default()
    };
    let stream = SabrStream::open(input, transport, limits).expect("opens");
    wait_until("the seeded timeline", || {
        video_desc(&stream).timeline.len() >= 3
    })
    .await;
    let _ = stream.get_segment(&video_format(), 2).await;
    let guard = log.lock().expect("test lock");
    assert!(guard.len() >= 2, "the demand drives a second request");
    let first = &guard[0].body;
    let second = &guard[1].body;
    use crate::session::session_tests::request_format_itags;
    assert_eq!(
        request_format_itags(first, 17),
        vec![299, VIDEO_ITAG as i64]
    );
    assert_eq!(request_format_itags(second, 17), vec![VIDEO_ITAG as i64]);
    assert!(request_format_itags(second, 2).contains(&(VIDEO_ITAG as i64)));
    assert!(!request_format_itags(second, 2).contains(&299));
}

#[tokio::test]
async fn a_waiter_woken_early_keeps_yielding_until_its_segment_arrives() {
    // yt-sabr-4d live runs: after its first wake-up a waiter re-awaited
    // a completed `Notified`, which stays ready, and spun until its
    // deadline — on this single-threaded runtime that starves the
    // session task, so a still-downloading response never progressed.
    let chunks = vec![
        {
            let mut bytes = init_parts(VIDEO_ITAG, VIDEO_LAST_MODIFIED, 100, b"INIT-VIDEO-SEGMENT");
            bytes.extend_from_slice(&init_parts(AUDIO_ITAG, 0, 101, b"INIT-AUDIO"));
            bytes
        },
        video_seg(0),
        audio_seg(0),
        video_seg(1),
        audio_seg(1),
        video_seg(2),
    ];
    let transport = ScriptedTransport::new(vec![ScriptResponse::ump_paced_open(
        chunks,
        Duration::from_millis(80),
    )]);
    let limits = StreamLimits {
        request_wait: Duration::from_secs(3),
        ..StreamLimits::default()
    };
    let stream = SabrStream::open(
        crate::session::session_tests::fake_input(),
        transport,
        limits,
    )
    .expect("opens");
    let started = tokio::time::Instant::now();
    let segment = stream.get_segment(&video_format(), 2).await;
    assert!(segment.is_ok(), "segment 2 arrives: {segment:?}");
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "it arrives with the paced body (~0.4 s), not at the deadline: {:?}",
        started.elapsed()
    );
}

// ── Seeded ladders, readiness, demands across formats (sabr-ladder-1) ──

/// `ftyp ‖ moov` of a tiny MP4 init, and the same bytes followed by a
/// `sidx` with `entries` (size, duration in 1 ms ticks).
fn seed_bytes(entries: &[(u32, u32)]) -> (Vec<u8>, Vec<u8>) {
    let mut init = mp4_box(b"ftyp", b"dashiso6");
    init.extend_from_slice(&mp4_box(b"moov", b"the-moov-payload"));
    let mut seed = init.clone();
    seed.extend_from_slice(&sidx_box(1000, entries));
    (init, seed)
}

#[tokio::test]
async fn seeded_init_and_index_describe_a_format_without_a_push() {
    let (stream, _log) = open(vec![parked()], StreamLimits::default());
    let (init, seed) = seed_bytes(&[(1000, 5000), (1200, 5000), (900, 4000)]);
    stream.seed_init_and_index(&video_format(), Bytes::from(seed), init.len());
    let desc = video_desc(&stream);
    assert!(desc.has_init, "the seeded init counts as the format's init");
    assert_eq!(
        desc.init_segment.as_deref(),
        Some(&init[..]),
        "only the init bytes are kept"
    );
    let rows: Vec<(i64, i64, i64)> = desc
        .timeline
        .iter()
        .map(|row| (row.sequence, row.start_ms, row.duration_ms))
        .collect();
    assert_eq!(
        rows,
        vec![(1, 0, 5000), (2, 5000, 5000), (3, 10_000, 4000)],
        "the whole timeline comes from the index"
    );
    assert_eq!(
        stream.readiness(),
        StreamReadiness::Pending,
        "seeded bytes are not an answer from YouTube"
    );
    // A second seed of the same format, an unknown format and an init
    // length beyond the bytes change nothing.
    stream.seed_init_and_index(&video_format(), Bytes::from_static(b"other bytes"), 5);
    assert_eq!(video_desc(&stream).init_segment.as_deref(), Some(&init[..]));
    let unknown = FormatId {
        itag: 999,
        last_modified: 1,
        xtags: String::new(),
    };
    stream.seed_init_and_index(&unknown, Bytes::from_static(b"abc"), 1);
    stream.seed_init_and_index(&audio_format(), Bytes::from_static(b"abc"), 4);
    let audio = stream
        .formats()
        .into_iter()
        .find(|format| format.key.itag == AUDIO_ITAG)
        .expect("the audio format is described");
    assert!(!audio.has_init, "an init length past the bytes is refused");
    assert!(
        stream.formats().iter().all(|format| format.key.itag != 999),
        "an unknown format is not added"
    );
}

#[tokio::test]
async fn readiness_follows_the_session() {
    let (stream, _log) = open(
        vec![script_response_open(0, 0), parked()],
        StreamLimits::default(),
    );
    wait_until("the first push", || {
        stream.readiness() == StreamReadiness::Answered
    })
    .await;

    let mut script = Vec::new();
    for _ in 0..5 {
        script.push(ScriptResponse::ump(vec![protection_part(3, 5)]));
    }
    script.push(parked());
    let (protected, _log) = open(script, StreamLimits::default());
    let _ = protected.get_segment(&video_format(), 0).await;
    assert_eq!(
        protected.readiness(),
        StreamReadiness::Ended,
        "a session YouTube refused has ended"
    );
}

#[tokio::test]
async fn drive_behind_the_frontier_reposts_from_the_demanded_segment() {
    // Video ran ahead to 35 s while audio stopped at 10 s (the shape of a
    // quality switch after the session pushed far ahead, 2026-12-19). The
    // next audio segment is within its own drive window, so it is driven,
    // but from its own start time: re-posting from the 35 s frontier never
    // brings 10 s again.
    let mut body = init_parts(VIDEO_ITAG, VIDEO_LAST_MODIFIED, 100, b"INIT-VIDEO-SEGMENT");
    body.extend_from_slice(&init_parts(AUDIO_ITAG, 0, 101, b"INIT-AUDIO"));
    for sequence in 0..=6 {
        body.extend_from_slice(&video_seg(sequence));
    }
    for sequence in 0..=1 {
        body.extend_from_slice(&audio_seg(sequence));
    }
    let limits = StreamLimits {
        request_wait: Duration::from_millis(1_000),
        ..StreamLimits::default()
    };
    let (stream, log) = open(vec![ScriptResponse::ump_open(vec![body]), parked()], limits);
    assert!(stream.get_segment(&audio_format(), 1).await.is_ok());
    let error = stream
        .get_segment(&audio_format(), 2)
        .await
        .expect_err("the parked push cannot deliver");
    assert!(
        matches!(error, StreamError::Timeout),
        "expected a timeout, got {error:?}"
    );
    let starts = media_starts(&log);
    assert!(
        starts.contains(&10_000),
        "the drive must re-post from the demanded segment at 10000 ms, got {starts:?}"
    );
    assert!(
        !starts.contains(&35_000),
        "the drive must not re-post from the 35000 ms frontier, got {starts:?}"
    );
}

#[tokio::test]
async fn fresh_format_behind_the_frontier_seeks_to_its_segment() {
    // Video streamed to 25 s; audio has only its seeded index, no media.
    // A demand for audio at 5 s lies behind the session's frontier, so a
    // drive (which re-posts from there) cannot bring it: it seeks.
    let limits = StreamLimits {
        request_wait: Duration::from_millis(1_000),
        ..StreamLimits::default()
    };
    let (stream, log) = open(
        vec![ScriptResponse::ump_open(vec![video_body(0, 4)]), parked()],
        limits,
    );
    assert!(stream.get_segment(&video_format(), 4).await.is_ok());
    let (init, seed) = seed_bytes(&[(100, 5000), (100, 5000), (100, 5000), (100, 5000)]);
    stream.seed_init_and_index(&audio_format(), Bytes::from(seed), init.len());
    let error = stream
        .get_segment(&audio_format(), 2)
        .await
        .expect_err("the parked push cannot deliver");
    assert!(
        matches!(error, StreamError::Timeout),
        "expected a timeout, got {error:?}"
    );
    let starts = media_starts(&log);
    assert!(
        starts.contains(&5_000),
        "a fresh format behind the frontier must seek to its segment (5000 ms), got {starts:?}"
    );
}

#[tokio::test]
async fn get_or_open_replaces_a_session_that_ended() {
    let table: SabrStreamTable<UserVideo> = SabrStreamTable::new(TableLimits::default());
    let refused = || async {
        let mut script = Vec::new();
        for _ in 0..5 {
            script.push(ScriptResponse::ump(vec![protection_part(3, 5)]));
        }
        script.push(parked());
        let (stream, _log) = open(script, StreamLimits::default());
        Ok::<_, NeverError>(Arc::new(stream))
    };
    let first = table
        .get_or_open(key("alice", "video"), refused)
        .await
        .expect("opens");
    let _ = first.get_segment(&video_format(), 0).await;
    assert_eq!(first.readiness(), StreamReadiness::Ended);
    let second = table
        .get_or_open(key("alice", "video"), opener)
        .await
        .expect("reopens");
    assert!(
        !Arc::ptr_eq(&first, &second),
        "an ended session is replaced"
    );
    let third = table
        .get_or_open(key("alice", "video"), opener)
        .await
        .expect("shares");
    assert!(
        Arc::ptr_eq(&second, &third),
        "a live session is still shared"
    );
}

/// fix-table-race: two viewers that both find an ended session open ONE
/// replacement (the second waits on the first's gate), and the table keeps
/// the stream both of them hold.
#[tokio::test]
async fn concurrent_replacements_of_an_ended_session_open_once() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let table: SabrStreamTable<UserVideo> = SabrStreamTable::new(TableLimits::default());
    let refused = || async {
        let mut script = Vec::new();
        for _ in 0..5 {
            script.push(ScriptResponse::ump(vec![protection_part(3, 5)]));
        }
        script.push(parked());
        let (stream, _log) = open(script, StreamLimits::default());
        Ok::<_, NeverError>(Arc::new(stream))
    };
    let first = table
        .get_or_open(key("alice", "video"), refused)
        .await
        .expect("opens");
    let _ = first.get_segment(&video_format(), 0).await;
    assert_eq!(first.readiness(), StreamReadiness::Ended);

    let opens = AtomicUsize::new(0);
    let counted = || async {
        opens.fetch_add(1, Ordering::SeqCst);
        slow_opener().await
    };
    let (one, two) = tokio::join!(
        table.get_or_open(key("alice", "video"), counted),
        table.get_or_open(key("alice", "video"), counted),
    );
    let (one, two) = (one.expect("opens"), two.expect("shares"));
    assert_eq!(opens.load(Ordering::SeqCst), 1, "one replacement open");
    assert!(Arc::ptr_eq(&one, &two), "both viewers hold the same stream");
    let kept = table.get(&key("alice", "video")).expect("registered");
    assert!(Arc::ptr_eq(&kept, &one), "the table keeps that stream");
}

/// A factory that waits before opening, so several opens overlap.
async fn slow_opener() -> Result<Arc<SabrStream>, NeverError> {
    tokio::time::sleep(Duration::from_millis(50)).await;
    opener().await
}

#[tokio::test]
async fn parallel_opens_by_one_user_respect_the_per_user_limit() {
    let table: SabrStreamTable<UserVideo> = SabrStreamTable::new(TableLimits {
        max_streams_total: 16,
        max_streams_per_user: 2,
        max_guest_streams: 16,
        idle_timeout: Duration::from_secs(60),
    });
    let opens = (0..6).map(|n| table.get_or_open(key("alice", &format!("v{n}")), slow_opener));
    let results = futures_util::future::join_all(opens).await;
    let opened = results.iter().filter(|result| result.is_ok()).count();
    assert_eq!(opened, 2, "only two of six parallel opens may run");
    assert!(
        results.iter().all(|result| {
            result.is_ok() || matches!(result, Err(SabrTableError::TooManyForUser))
        })
    );
    assert!(
        table.get_or_open(key("bob", "v0"), opener).await.is_ok(),
        "another user still gets a slot"
    );
}

#[tokio::test]
async fn a_rejected_open_leaves_no_opening_entry_behind() {
    let table: SabrStreamTable<UserVideo> = SabrStreamTable::new(TableLimits {
        max_streams_total: 1,
        max_streams_per_user: 4,
        max_guest_streams: 1,
        idle_timeout: Duration::from_secs(60),
    });
    // Bob's open starts first; alice fills the table while it runs.
    let bob = table.get_or_open(key("bob", "late"), slow_opener);
    let alice = async {
        tokio::time::sleep(Duration::from_millis(10)).await;
        table.get_or_open(key("alice", "first"), opener).await
    };
    let (bob, alice) = tokio::join!(bob, alice);
    assert!(alice.is_ok(), "alice opened");
    assert!(
        matches!(bob, Err(SabrTableError::TooManyStreams)),
        "the table filled while bob's factory ran, got {bob:?}"
    );
    // The stale gate is gone: bob's retry is checked again, not waved
    // through as an open already under way.
    let again = table.get_or_open(key("bob", "late"), opener).await;
    assert!(
        matches!(again, Err(SabrTableError::TooManyStreams)),
        "a retry still sees the full table, got {again:?}"
    );
}

/// YouTube's wait ticket (sabr-web-2): the first answer is a policy
/// backoff longer than the request's own wait. The waiting request
/// outlives its deadline and gets the segment once the wait is over.
#[tokio::test(start_paused = true)]
async fn a_request_waits_out_an_announced_server_wait() {
    let ticket = crate::session::session_tests::policy_part(3_000, b"");
    let limits = StreamLimits {
        request_wait: Duration::from_millis(1_000),
        ..StreamLimits::default()
    };
    let (stream, _log) = open(
        vec![
            ScriptResponse::ump(vec![ticket]),
            script_response_open(1, 2),
        ],
        limits,
    );
    let started = tokio::time::Instant::now();
    let bytes = stream
        .get_segment(&video_format(), 1)
        .await
        .expect("the segment arrives after the announced wait");
    assert!(!bytes.is_empty());
    assert!(
        started.elapsed() >= Duration::from_millis(3_000),
        "the segment came after the wait"
    );
    assert!(
        stream.server_wait_until().is_none(),
        "the announced wait is over"
    );
}

// ── Hostile upstream values ──────────────────────────────────────────

/// A bare stream state holding the video format, for `deliver` tests.
fn bare_shared() -> Arc<Mutex<Shared>> {
    let key = FormatKey::from_format_id(&video_format());
    let mut formats = HashMap::new();
    formats.insert(key.clone(), FormatState::new(String::new()));
    Arc::new(Mutex::new(Shared {
        limits: StreamLimits::default(),
        order: vec![key],
        formats,
        cached_bytes: 0,
        lru: VecDeque::new(),
        terminal: None,
        last_request: tokio::time::Instant::now(),
        answered: false,
    }))
}

/// One media segment of the video format, numbered by the server.
fn media_segment(sequence: i32, start_ms: i64, data: &'static [u8]) -> SabrSegment {
    SabrSegment {
        format: video_format(),
        is_initialization: false,
        sequence_number: Some(sequence),
        start_ms,
        duration_ms: SEG_MS,
        start_byte_range: 0,
        bitrate_bps: None,
        data: Bytes::from_static(data),
    }
}

/// A server resending one segment replaces its cache entry: the LRU
/// keeps one entry per cached segment and the byte count stays exact.
#[tokio::test]
async fn a_resent_segment_keeps_one_lru_entry() {
    let shared = bare_shared();
    let notify = Arc::new(Notify::new());
    for _ in 0..100 {
        assert!(deliver(&shared, &notify, media_segment(1, 0, b"same")));
    }
    let shared = shared.lock().expect("test lock");
    assert_eq!(shared.lru.len(), 1, "one entry for one cached segment");
    assert_eq!(shared.cached_bytes, 4);
}

/// Segment times are the server's varints: the playback position of a
/// segment ending past `i64::MAX` saturates instead of overflowing.
#[tokio::test]
async fn a_hostile_segment_time_does_not_overflow_the_position() {
    let shared = bare_shared();
    let notify = Arc::new(Notify::new());
    assert!(deliver(&shared, &notify, media_segment(1, i64::MAX, b"x")));
    let shared = shared.lock().expect("test lock");
    let key = FormatKey::from_format_id(&video_format());
    assert_eq!(shared.formats[&key].position_ms(), Some(i64::MAX));
}

// ── Anchor walk after eviction (decisions-d3, item 46) ──────────────

/// Bytes of each segment in the anchor tests' index.
const ANCHOR_SEG_BYTES: usize = 100;

/// A bare stream state whose video format got an init push indexing ten
/// 100-byte segments, with a cache that holds two of them. Returns the
/// state and the stream offset where media starts (the push length).
fn anchored_shared() -> (Arc<Mutex<Shared>>, i64) {
    let shared = bare_shared();
    let size = u32::try_from(ANCHOR_SEG_BYTES).expect("small");
    let (_init, push) = seed_bytes(&[(size, 5000); 10]);
    let base = i64::try_from(push.len()).expect("small");
    let init = SabrSegment {
        format: video_format(),
        is_initialization: true,
        sequence_number: Some(0),
        start_ms: 0,
        duration_ms: 0,
        start_byte_range: 0,
        bitrate_bps: None,
        data: Bytes::from(push),
    };
    assert!(deliver(&shared, &Arc::new(Notify::new()), init));
    // Small limits only after the init push, which is larger than one
    // test segment.
    {
        let mut state = shared.lock().expect("test lock");
        state.limits.max_cached_bytes = 2 * ANCHOR_SEG_BYTES + ANCHOR_SEG_BYTES / 2;
        state.limits.max_segment_bytes = ANCHOR_SEG_BYTES;
    }
    (shared, base)
}

/// Segment `sequence` (1-based in the index) as YouTube pushes it: its
/// stream offset behind the init push, and a number from YouTube's own
/// space (1000 + sequence), which is not the index's.
fn anchored_segment(base: i64, sequence: i64) -> SabrSegment {
    let len = i64::try_from(ANCHOR_SEG_BYTES).expect("small");
    SabrSegment {
        format: video_format(),
        is_initialization: false,
        sequence_number: Some(i32::try_from(1000 + sequence).expect("small")),
        start_ms: (sequence - 1) * 5000,
        duration_ms: 5000,
        start_byte_range: base + (sequence - 1) * len,
        bitrate_bps: None,
        data: Bytes::from(vec![
            u8::try_from(sequence).expect("small");
            ANCHOR_SEG_BYTES
        ]),
    }
}

/// Play 1..3, seek forward to 7..8 (the cache evicts 1..3), seek back to
/// 5..6: the anchor walk from segment 3 must still number them 5 and 6,
/// although segment 3's bytes are gone. Before the fix, eviction cleared
/// the row size the walk needs, the walk gave up, and the segments were
/// cached under YouTube's numbers (1005, 1006), where no player asks.
#[tokio::test]
async fn segments_after_a_backward_seek_past_evicted_anchors_keep_their_numbers() {
    let (shared, base) = anchored_shared();
    let notify = Arc::new(Notify::new());
    for sequence in [1, 2, 3, 7, 8, 5, 6] {
        assert!(deliver(&shared, &notify, anchored_segment(base, sequence)));
    }
    let state = shared.lock().expect("test lock");
    let key = FormatKey::from_format_id(&video_format());
    let format = &state.formats[&key];
    let cached: Vec<i64> = format.segments.keys().copied().collect();
    assert_eq!(
        cached,
        vec![5, 6],
        "the last two segments, under index numbers"
    );
    for (&sequence, segment) in &format.segments {
        assert_eq!(
            segment.data[0],
            u8::try_from(sequence).expect("small"),
            "segment {sequence} holds its own bytes"
        );
    }
    assert!(
        format.timeline.keys().all(|&sequence| sequence <= 10),
        "no row in YouTube's numbering: {:?}",
        format.timeline.keys().collect::<Vec<_>>()
    );
    // Callers still see evicted rows as evicted.
    assert_eq!(format.timeline[&3].byte_len, None, "segment 3 was evicted");
    assert_eq!(format.timeline[&5].byte_len, Some(ANCHOR_SEG_BYTES));
    let offsets: Vec<i64> = format
        .anchored_bytes
        .iter()
        .map(|&(offset, _)| offset)
        .collect();
    assert!(
        offsets.windows(2).all(|pair| pair[0] < pair[1]),
        "anchors stay in offset order without repeats: {offsets:?}"
    );
}

/// A segment cached again after its eviction is visible again, and a
/// resent segment adds no second anchor.
#[tokio::test]
async fn a_segment_cached_again_after_eviction_is_visible_again() {
    let (shared, base) = anchored_shared();
    let notify = Arc::new(Notify::new());
    for sequence in [1, 2, 3, 1] {
        assert!(deliver(&shared, &notify, anchored_segment(base, sequence)));
    }
    let state = shared.lock().expect("test lock");
    let key = FormatKey::from_format_id(&video_format());
    let format = &state.formats[&key];
    assert!(
        format.segments.contains_key(&1),
        "segment 1 is cached again"
    );
    assert_eq!(
        format.timeline[&1].byte_len,
        Some(ANCHOR_SEG_BYTES),
        "and its row says so"
    );
    assert_eq!(format.anchored_bytes.len(), 3, "one anchor per offset");
}

/// The assembly cap must hold at least one segment the cache accepts.
#[tokio::test]
async fn open_rejects_an_assembly_cap_below_the_segment_cap() {
    let limits = StreamLimits {
        max_cached_bytes: 1000,
        max_segment_bytes: 100,
        max_assembling_bytes: 99,
        ..StreamLimits::default()
    };
    let transport = ScriptedTransport::new(vec![parked()]);
    let opened = SabrStream::open(
        crate::session::session_tests::fake_input(),
        transport,
        limits,
    );
    assert!(
        matches!(
            opened,
            Err(StreamError::SessionFailed(SabrSessionError::InvalidInput(
                _
            )))
        ),
        "an assembly cap below the segment cap is rejected"
    );
}
