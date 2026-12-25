//! sabr-web-3/5: a WEB session's requests against the redacted layout of
//! a real signed-in Chromium (`tests/fixtures/browser_layout.txt`, made
//! from two captures of 2026-12-24). The differences left are listed
//! below, each with its reason.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use crate::browser_state::{
    BrowserAbrState, ManualSelection, MediaCapabilities, RequestStage, VIDEO_CODEC_AV1,
    VideoCapability,
};
use crate::messages::{ClientAbrState, VideoPlaybackAbrRequest};
use crate::proto::{Reader, Value};
use crate::session::session_tests::{
    RecordedRequest, ScriptResponse, ScriptedTransport, fake_input, redirect_part, request_int64,
    requests, segment_parts,
};
use crate::session::{SabrClientIdentity, SabrInnertubeClient, SabrItem, SabrSession};

const FIXTURE: &str = include_str!("../tests/fixtures/browser_layout.txt");

/// The latency (57) needs a previous request: a session's first request
/// has none, as the browser's first request on a page has none.
const FIRST_REQUEST_LACKS: &[u32] = &[57];
/// State 76 is there for some videos and not for others (a property of
/// the video Renard cannot see); Renard always sends it, as most do.
const PER_VIDEO_STATE: &[u32] = &[76];
/// The preferred formats (16/17): the browser plays whatever format
/// YouTube picks, Renard's player needs the exact one it asked for, and
/// without 17 YouTube keeps its own codec (live 12-24). The browser sends
/// 16 for a video with several audio tracks.
const PREFERRED_FORMATS: &[u32] = &[16, 17];

const BROWSER_VERSION: &str = "2.20261222.00.00";

fn section(name: &str) -> HashMap<&'static str, &'static str> {
    let mut lines = FIXTURE
        .lines()
        .skip_while(|line| *line != format!("[{name}]"));
    lines.next().expect("the fixture has the section");
    lines
        .take_while(|line| !line.starts_with('['))
        .filter_map(|line| line.split_once(' '))
        .collect()
}

fn numbers(list: &str) -> Vec<u32> {
    list.split(',')
        .map(|n| n.parse().expect("a field number"))
        .collect()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).expect("hex"))
        .collect()
}

/// The field numbers of a message in wire order, runs collapsed.
fn layout(bytes: &[u8]) -> Vec<u32> {
    let mut out: Vec<u32> = Vec::new();
    for entry in Reader::new(bytes) {
        let (number, _) = entry.expect("a valid message");
        if out.last() != Some(&number) {
            out.push(number);
        }
    }
    out
}

fn field(bytes: &[u8], number: u32) -> &[u8] {
    Reader::new(bytes)
        .find_map(|entry| match entry {
            Ok((n, Value::LengthDelimited(value))) if n == number => Some(value),
            _ => None,
        })
        .expect("the field is present")
}

fn varints(bytes: &[u8]) -> HashMap<u32, u64> {
    Reader::new(bytes)
        .filter_map(|entry| match entry {
            Ok((n, Value::Varint(v))) => Some((n, v)),
            _ => None,
        })
        .collect()
}

/// How many bytes the length prefix of each top-level length-delimited
/// field takes, in wire order.
fn prefix_widths(bytes: &[u8]) -> Vec<(u32, usize)> {
    let mut widths = Vec::new();
    let mut at = 0;
    let varint = |at: &mut usize| {
        let (mut value, mut shift, start) = (0u64, 0, *at);
        loop {
            let byte = bytes[*at];
            *at += 1;
            value |= u64::from(byte & 0x7f) << shift;
            shift += 7;
            if byte & 0x80 == 0 {
                return (value, *at - start);
            }
        }
    };
    while at < bytes.len() {
        let (key, _) = varint(&mut at);
        match key & 7 {
            0 => {
                varint(&mut at);
            }
            2 => {
                let (length, width) = varint(&mut at);
                widths.push(((key >> 3) as u32, width));
                at += length as usize;
            }
            5 => at += 4,
            _ => at += 8,
        }
    }
    widths
}

/// The capability block a fixture blob describes, read back.
fn capabilities_of(blob: &[u8]) -> MediaCapabilities {
    let mut capabilities = MediaCapabilities::default();
    for entry in Reader::new(blob) {
        match entry.expect("valid") {
            (1, Value::LengthDelimited(video)) => {
                let v = varints(video);
                let get = |n| i64::try_from(v[&n]).expect("small");
                capabilities.video.push(VideoCapability {
                    codec: get(1) as i32,
                    height: get(3) as i32,
                    width: get(4) as i32,
                    fps: get(11) as i32,
                    bitrate: get(12),
                });
            }
            (2, Value::LengthDelimited(audio)) => {
                capabilities.audio.push(varints(audio)[&1] as i32)
            }
            _ => {}
        }
    }
    capabilities
}

fn without(list: &[u32], gaps: &[u32]) -> Vec<u32> {
    list.iter().copied().filter(|n| !gaps.contains(n)).collect()
}

/// The player state alone, in both request stages: same fields in the
/// same order, the same constants, and the capability blocks byte for
/// byte (including the browser's padded length inside field 38).
#[test]
fn the_state_matches_the_browser_layout() {
    for (name, stage, manual) in [
        ("first", RequestStage::First, None),
        ("streaming", RequestStage::Streaming, None),
        (
            "manual",
            RequestStage::Streaming,
            Some(ManualSelection {
                since_ms: 5909,
                resolution: 1080,
            }),
        ),
    ] {
        let fixture = section(name);
        let blob38 = unhex(fixture["blob38"]);
        let capabilities = capabilities_of(&blob38);
        assert_eq!(capabilities.video[0].codec, VIDEO_CODEC_AV1, "decoded");
        let request = VideoPlaybackAbrRequest {
            client_abr_state: Some(ClientAbrState {
                viewport_width: 1920,
                viewport_height: 1080,
                bandwidth_estimate: 655_360,
                enabled_track_types: 3,
                browser: Some(BrowserAbrState {
                    capabilities,
                    stage,
                    manual,
                    latency_ms: Some(138),
                    ..Default::default()
                }),
                ..Default::default()
            }),
            browser_encoding: true,
            ..Default::default()
        };
        let body = request.to_bytes();
        assert_eq!(
            prefix_widths(&body),
            vec![(1, 3)],
            "{name}: the state's padded length"
        );
        let state = field(&body, 1);
        assert_eq!(
            without(&layout(state), PER_VIDEO_STATE),
            without(&numbers(fixture["state"]), PER_VIDEO_STATE),
            "{name}: state fields"
        );
        let values = varints(state);
        for pair in fixture["scalars"].split(' ') {
            let (number, value) = pair.split_once('=').expect("n=v");
            let number: u32 = number.parse().expect("number");
            assert_eq!(
                values.get(&number).map(u64::to_string).as_deref(),
                Some(value),
                "{name}: state field {number}"
            );
        }
        assert_eq!(
            hex(field(state, 38)),
            fixture["blob38"],
            "{name}: capabilities"
        );
        assert_eq!(
            hex(field(state, 72)),
            fixture["blob72"],
            "{name}: display block"
        );
        assert_eq!(hex(field(state, 79)), fixture["blob79"], "{name}: field 79");
    }
}

fn web_identity() -> SabrClientIdentity {
    SabrClientIdentity::from_innertube(SabrInnertubeClient {
        client_name: 1,
        // The hard-coded fallback; the live version replaces it.
        client_version: "2.20241216.05.00",
        os_name: "",
        os_version: "",
        device_model: "",
        user_agent: "Mozilla/5.0 (X11; Linux x86_64; rv:128.0) Gecko/20100101 Firefox/128.0",
    })
    .with_client_version(BROWSER_VERSION)
}

/// A WEB session's first request: the URL parameters in the browser's
/// order with `rn` from 1 and `cver`, the client info, the request and
/// streamer-context layout, and the padded length prefixes.
#[tokio::test]
async fn a_web_session_sends_the_browser_layout() {
    let fixture = section("first");
    let mut input = fake_input();
    input.identity = web_identity();
    input.po_token = Some(b"fake-token".to_vec());
    assert!(
        input.identity.is_browser(),
        "the WEB client sends the browser layout"
    );
    let transport = ScriptedTransport::new(vec![
        ScriptResponse::ump(vec![]),
        ScriptResponse::ump(vec![]),
    ]);
    let log = transport.requests();
    let mut session = SabrSession::start(input, transport).expect("starts");
    while let Some(item) = session.next_item().await {
        if matches!(item, SabrItem::EndOfStream) {
            break;
        }
    }
    let log = requests(&log);
    assert!(log.len() >= 2, "two requests");
    for request in &log {
        assert!(
            !layout(&request.body).contains(&4),
            "rn {}: a WEB request never carries the media start time",
            request.query.rn
        );
    }
    let first = &log[0];

    let query = serde_json::to_value(&first.query).expect("plain data");
    let keys: Vec<String> = serde_json::to_string(&first.query)
        .expect("plain data")
        .trim_matches(|c| c == '{' || c == '}')
        .split(',')
        .map(|pair| {
            pair.split(':')
                .next()
                .unwrap_or_default()
                .trim_matches('"')
                .to_owned()
        })
        .collect();
    assert_eq!(
        keys.join(","),
        fixture["query"],
        "the URL parameters in the browser's order"
    );
    assert_eq!(query["cver"], BROWSER_VERSION);
    assert_eq!(first.query.rn, 1, "the browser counts from 1");
    assert_eq!(log[1].query.rn, 2);

    let body = &first.body;
    assert_eq!(
        without(&layout(body), PREFERRED_FORMATS),
        without(&numbers(fixture["top"]), PREFERRED_FORMATS),
        "request fields"
    );
    for (number, width) in prefix_widths(body) {
        let expected = if number == 5 { 1 } else { 3 };
        assert_eq!(width, expected, "length prefix of field {number}");
    }
    let streamer = field(body, 19);
    assert_eq!(
        layout(streamer),
        numbers(fixture["streamer"]),
        "streamer context"
    );
    assert!(
        prefix_widths(streamer).contains(&(1, 3)),
        "client info padded"
    );
    let client = field(streamer, 1);
    assert_eq!(layout(client), numbers(fixture["client"]), "client info");
    let strings: HashMap<u32, String> = Reader::new(client)
        .filter_map(|entry| match entry {
            Ok((n, Value::LengthDelimited(v))) => {
                Some((n, String::from_utf8_lossy(v).into_owned()))
            }
            Ok((n, Value::Varint(v))) => Some((n, v.to_string())),
            _ => None,
        })
        .collect();
    for pair in fixture["client_values"].split(' ') {
        let (number, value) = pair.split_once('=').expect("n=v");
        let number: u32 = number.parse().expect("number");
        assert_eq!(strings[&number], value, "client info field {number}");
    }
    assert_eq!(strings[&17], BROWSER_VERSION, "the live client version");
    assert_eq!(
        layout(field(body, 1)),
        without(&numbers(fixture["state"]), FIRST_REQUEST_LACKS),
        "state fields"
    );
}

/// Other clients keep their own (minimal) encoding and URL.
#[tokio::test]
async fn other_clients_keep_their_layout() {
    let transport = ScriptedTransport::new(vec![ScriptResponse::ump(vec![])]);
    let log = transport.requests();
    let input = fake_input();
    assert!(
        !input.identity.is_browser(),
        "the IOS test identity is no browser"
    );
    let mut session = SabrSession::start(input, transport).expect("starts");
    while let Some(item) = session.next_item().await {
        if matches!(item, SabrItem::EndOfStream) {
            break;
        }
    }
    let log = requests(&log);
    assert_eq!(log[0].query.rn, 0);
    assert_eq!(log[0].query.cver, None);
    assert!(
        prefix_widths(&log[0].body)
            .iter()
            .all(|(_, width)| *width < 3),
        "minimal length prefixes"
    );
}

fn web_session(script: Vec<ScriptResponse>) -> (SabrSession, Arc<Mutex<Vec<RecordedRequest>>>) {
    let mut input = fake_input();
    input.identity = web_identity();
    let transport = ScriptedTransport::new(script);
    let log = transport.requests();
    (SabrSession::start(input, transport).expect("starts"), log)
}

async fn drain(session: &mut SabrSession) {
    while let Some(item) = session.next_item().await {
        if matches!(item, SabrItem::EndOfStream) {
            break;
        }
    }
}

/// sabr-web-5: a WEB session seeks the way the browser does, by its
/// player time (state 28) alone: no media start time, no buffered ranges
/// from before the seek.
#[tokio::test]
async fn a_web_seek_moves_the_player_time() {
    let (mut session, log) = web_session(vec![
        ScriptResponse::ump(vec![segment_parts(0, 137, b"A", 0, 4000)]),
        ScriptResponse::endless(),
        ScriptResponse::ump(vec![segment_parts(0, 137, b"B", 5_000, 1_000)]),
    ]);
    let first = session.next_item().await;
    assert!(
        matches!(first, Some(SabrItem::Segment(_))),
        "the first segment arrives: {first:?}"
    );
    session.seek(5_000);
    drain(&mut session).await;
    let log = requests(&log);
    let seek = log
        .iter()
        .skip(1)
        .find(|entry| request_int64(field(&entry.body, 1), 28) == Some(5_000))
        .expect("a request reports the player time 5000 ms");
    assert_eq!(request_int64(&seek.body, 4), None, "no media start time");
    assert!(
        !layout(&seek.body).contains(&3),
        "the buffered ranges from before the seek are dropped"
    );
}

/// sabr-web-5: a WEB session follows a redirect to the target URL as
/// given (its query carries its own signature and routing), without the
/// parameters every request appends, which the target echoes.
#[tokio::test]
async fn a_web_redirect_keeps_the_target_query() {
    let (mut session, log) = web_session(vec![
        ScriptResponse::ump(vec![redirect_part(
            "https://rotated.invalid/videoplayback?sig=9&cpn=x&cver=y&alr=yes&redirect_counter=1",
        )]),
        ScriptResponse::ump(vec![segment_parts(0, 137, b"DATA", 0, 4000)]),
    ]);
    drain(&mut session).await;
    let log = requests(&log);
    assert!(
        log.len() >= 2,
        "redirect, then the rotated request: {}",
        log.len()
    );
    assert_eq!(
        log[1].url, "https://rotated.invalid/videoplayback?sig=9&redirect_counter=1",
        "the target's own query, without our parameters"
    );
}

/// Only the parameters every request appends are dropped; a target
/// without a query stays as it is; plain http is refused.
#[test]
fn redirect_targets_drop_only_our_parameters() {
    assert_eq!(
        crate::session::redirect_target("https://h.invalid/p?rn=3&a=1&cpnx=2").as_deref(),
        Some("https://h.invalid/p?a=1&cpnx=2")
    );
    assert_eq!(
        crate::session::redirect_target("https://h.invalid/p").as_deref(),
        Some("https://h.invalid/p")
    );
    assert_eq!(
        crate::session::redirect_target("http://h.invalid/p?a=1"),
        None
    );
}
