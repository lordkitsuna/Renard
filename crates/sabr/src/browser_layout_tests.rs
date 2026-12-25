//! sabr-web-3: a WEB session's requests against the redacted layout of a
//! real signed-in Chromium (`tests/fixtures/browser_layout.txt`, made
//! from the capture of 2026-12-24). The differences still left are
//! listed in `KNOWN_GAPS_*`: closing one (sabr-web-5) shrinks a list.

use std::collections::HashMap;

use crate::browser_state::{
    BrowserAbrState, MediaCapabilities, RequestStage, VIDEO_CODEC_AV1, VideoCapability,
};
use crate::messages::{ClientAbrState, VideoPlaybackAbrRequest};
use crate::proto::{Reader, Value};
use crate::session::session_tests::{ScriptResponse, ScriptedTransport, fake_input, requests};
use crate::session::{SabrClientIdentity, SabrInnertubeClient, SabrSession};

const FIXTURE: &str = include_str!("../tests/fixtures/browser_layout.txt");

/// State fields the browser sends and Renard not yet: 57 (a per-request
/// latency, sabr-web-5).
const KNOWN_GAPS_STATE: &[u32] = &[57];
/// Top-level fields Renard sends and the browser does not: the preferred
/// audio/video formats (16/17; the browser sends 16 only for a video with
/// several audio tracks) and the media start time (4, never in the
/// browser). Session behaviour, sabr-web-5.
const KNOWN_EXTRA_TOP: &[u32] = &[4, 16, 17];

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
    for (name, stage) in [
        ("first", RequestStage::First),
        ("streaming", RequestStage::Streaming),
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
            layout(state),
            without(&numbers(fixture["state"]), KNOWN_GAPS_STATE),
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
        if matches!(item, crate::session::SabrItem::EndOfStream) {
            break;
        }
    }
    let log = requests(&log);
    assert!(log.len() >= 2, "two requests");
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
        without(&layout(body), KNOWN_EXTRA_TOP),
        numbers(fixture["top"]),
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
        without(&numbers(fixture["state"]), KNOWN_GAPS_STATE),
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
        if matches!(item, crate::session::SabrItem::EndOfStream) {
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
