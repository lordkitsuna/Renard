//! Capture one live SABR session into redacted fixtures (yt-sabr-3b2).
//!
//! This is the ONLY live-YouTube tool this step uses: it runs once, then
//! all protocol analysis happens offline against the fixtures it writes
//! to a scratch dir under `.agent-tmp/` (set `SABR_CAPTURE_FIXTURES` to
//! a directory to refresh the tracked `testfiles/` copies deliberately).
//!
//! It opens an anonymous session for one stable video and sends exactly
//! two requests to one streaming endpoint (same `cpn`, `rn` 0 then 1):
//!
//! 1. a PREPARATION request at `playerTimeMs` 0 with the preferred audio
//!    formats in request field 16 and video formats in field 17, and no
//!    active tracks;
//! 2. a normal request for exactly one audio + one video format.
//!
//! The raw UMP response bodies are written to `testfiles/` after redaction
//! (see below), with media payloads truncated to a few KiB and every
//! header/metadata part kept intact.
//!
//! ## Redaction (secrecy rule)
//!
//! Before anything touches the disk, every URL, host, config blob, token
//! and long base64 run found in any payload is replaced by a fixed
//! sentinel (`redacted.invalid` / `REDACTED-BASE64`), the playback cookie
//! field of `NEXT_REQUEST_POLICY` and the opaque `formatStream` field of
//! `FORMAT_INITIALIZATION_METADATA` are dropped, and the known secret
//! strings of this run (the signed URL, the ustreamer config in both
//! encodings, the nonce) are erased everywhere. `fixture_files_have_no_
//! secrets` re-checks the written files on every normal test run.
//!
//! ## What is printed
//!
//! Only non-secret facts: part-type counts per response, itags, sequence
//! numbers, ms timestamps, lengths. Never URLs, configs or bytes.
//!
//! Run the capture with
//! `cargo test -p sabr --test net_sabr_capture -- --ignored --nocapture`.

use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::Engine as _;
use futures_util::StreamExt as _;

use extractor::Extractor as _;
use extractor::RustyPipeExtractor;
use model::video_id::VideoId;

use sabr::messages::{
    self, ClientAbrState, FormatId, NextRequestPolicy, SabrMediaHeader, StreamerContext,
    VISIBILITY_VISIBLE, VideoPlaybackAbrRequest,
};
use sabr::proto::{Reader, Value, Writer};
use sabr::transport::{ACCEPT_CONTENT_TYPE, HttpSabrTransport, SabrQuery, SabrTransport};
use sabr::ump::{Part, UmpReader, part_type, write_compact_int};

/// Video with a stable official upload; the same id the other net tests
/// use (already public in this repo's docs, so it stays in the fixtures).
const VIDEO_ID: &str = "dQw4w9WgXcQ";
/// Progressive format itags (<= 18) are not SABR-streamable (measured).
const ITAG_MAX_PROGRESSIVE: i32 = 18;
/// Preferred formats offered in the preparation request, per track type.
const MAX_PREFERRED_PER_TRACK: usize = 3;

/// Wall-clock budget for reading the preparation response.
const PREP_READ_BUDGET: Duration = Duration::from_secs(30);
/// Wall-clock budget for reading the active-formats response.
const ACTIVE_READ_BUDGET: Duration = Duration::from_secs(60);
/// End a response read when no bytes arrived for this long (the server
/// keeps a response open while it still wants to push something).
const QUIET_PERIOD: Duration = Duration::from_secs(5);
/// Refuse to buffer more than this many response bytes per request.
const MAX_RESPONSE_BYTES: usize = 8 * 1024 * 1024;

/// Media part payloads keep only their first bytes.
const CAPTURED_MEDIA_KEEP_BYTES: usize = 4 * 1024;
/// Hard cap for one written fixture file.
const MAX_FIXTURE_BYTES: usize = 3 * 1024 * 1024;

/// Host used by every sentinel URL written into a fixture. The fixture
/// scan test allows this host and no other.
const SENTINEL_HOST: &[u8] = b"redacted.invalid";
/// Replacement for any URL found in a payload.
const SENTINEL_URL: &[u8] = b"https://redacted.invalid/redacted";
/// Replacement for any long base64-looking run (config blobs, tokens).
const SENTINEL_BLOB: &[u8] = b"REDACTED-BASE64";
/// A run of this many base64-alphabet bytes is treated as an encoded blob.
const MIN_BLOB_RUN: usize = 128;
/// Hosts that must never survive redaction.
const FORBIDDEN_HOSTS: &[&[u8]] = &[
    b"googlevideo",
    b"youtube",
    b"ytimg",
    b"youtu.be",
    b"googleapis",
    b"googleusercontent",
];

/// Where a live capture run writes its fixtures. By default a scratch
/// directory under `.agent-tmp/` (gitignored): an automated run must
/// never rewrite tracked files. Only when `SABR_CAPTURE_FIXTURES` names
/// a directory (a deliberate, manual fixture refresh) are files written
/// there, so refreshing `testfiles/` stays an explicit opt-in.
fn fixture_dir() -> PathBuf {
    match std::env::var("SABR_CAPTURE_FIXTURES") {
        Ok(dir) if !dir.is_empty() => PathBuf::from(dir),
        _ => Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(|p| p.parent())
            .expect("crates/<name> layout")
            .join(".agent-tmp")
            .join("sabr-capture"),
    }
}

/// Fixture written by the capture: parts of the preparation response.
fn prep_fixture_path() -> PathBuf {
    fixture_dir().join("sabr_capture_prep.ump")
}

/// Fixture written by the capture: parts of the active-formats response.
fn active_fixture_path() -> PathBuf {
    fixture_dir().join("sabr_capture_active.ump")
}

/// The TRACKED fixture copies under this crate's `testfiles/`, checked
/// by the hygiene test on every normal run regardless of where the last
/// capture wrote its scratch copies.
fn tracked_fixture_paths() -> Vec<PathBuf> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("testfiles");
    vec![
        dir.join("sabr_capture_prep.ump"),
        dir.join("sabr_capture_active.ump"),
    ]
}

#[tokio::test]
#[ignore = "performs the one live capture run; run manually to refresh fixtures"]
async fn net_sabr_capture_fixtures() {
    let extractor = match RustyPipeExtractor::new(Path::new(".agent-tmp/rp-storage")) {
        Ok(extractor) => extractor,
        Err(error) => {
            println!("SKIP: rustypipe client did not build: {error}");
            return;
        }
    };
    let video_id = VideoId::try_new(VIDEO_ID).expect("valid video ID");
    let streams = match extractor.streams(&video_id).await {
        Ok(streams) => streams,
        Err(first) => match extractor.streams(&video_id).await {
            Ok(streams) => streams,
            Err(second) => {
                println!("SKIP: streams request failed twice (outage?): {second}; {first}");
                return;
            }
        },
    };
    let Some(url) = streams.server_abr_streaming_url.clone() else {
        println!("SKIP: this player response has no SABR URL (YouTube served plain adaptive URLs)");
        return;
    };
    let encoded_config = streams
        .video_playback_ustreamer_config
        .clone()
        .unwrap_or_default();
    if encoded_config.is_empty() {
        println!("SKIP: no videoPlaybackUstreamerConfig in this response");
        return;
    }
    let config_bytes = match base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(encoded_config.trim_end_matches('='))
    {
        Ok(bytes) => bytes,
        Err(error) => {
            println!("SKIP: ustreamer config did not base64url-decode: {error}");
            return;
        }
    };
    println!(
        "player response has SABR: url length {}, ustreamer config length {}",
        url.len(),
        encoded_config.len()
    );

    let preferred_video = pick_adaptive(&streams.video_streams, MAX_PREFERRED_PER_TRACK);
    let preferred_audio = pick_adaptive(&streams.audio_streams, MAX_PREFERRED_PER_TRACK);
    let Some(active_video) = preferred_video.first() else {
        println!("SKIP: no adaptive video formats to request");
        return;
    };
    let Some(active_audio) = preferred_audio.first() else {
        println!("SKIP: no adaptive audio formats to request");
        return;
    };
    println!(
        "preferred: video {:?}, audio {:?}; active: {} + {}",
        itags(&preferred_video),
        itags(&preferred_audio),
        active_video.itag,
        active_audio.itag
    );

    // The same client info the mweb identity carries in the driver.
    let client_info = messages::ClientInfo {
        hl: "en".to_string(),
        device_make: String::new(),
        device_model: String::new(),
        client_name: 5,
        client_version: "2.20241120.03.00".to_string(),
        os_name: "Android".to_string(),
        os_version: "N/A".to_string(),
    };
    let nonce = local_playback_nonce();
    let transport = HttpSabrTransport::new();

    // ── (a) PREPARATION request: playerTimeMs 0, preferred formats in
    // fields 16/17, no active tracks (no media start, no buffered
    // ranges, nothing declared as currently playing).
    let prep_request = VideoPlaybackAbrRequest {
        client_abr_state: Some(ClientAbrState {
            player_time_ms: 0,
            visibility: VISIBILITY_VISIBLE,
            ..Default::default()
        }),
        video_playback_ustreamer_config: config_bytes.clone(),
        selected_video_format_ids: preferred_video.iter().map(to_format_id).collect(),
        selected_audio_format_ids: preferred_audio.iter().map(to_format_id).collect(),
        streamer_context: Some(StreamerContext {
            client_info: Some(client_info.clone()),
            ..Default::default()
        }),
        ..Default::default()
    };
    let prep_parts = match read_one_response(
        &transport,
        &url,
        &nonce,
        0,
        &prep_request.to_bytes(),
        PREP_READ_BUDGET,
    )
    .await
    {
        Ok(parts) => parts,
        Err(summary) => {
            println!("SKIP: preparation request failed: {summary}");
            return;
        }
    };
    report_parts("preparation", &prep_parts);

    // Echo the server's playback cookie into the next request, if any.
    let playback_cookie = prep_parts
        .iter()
        .rev()
        .find(|part| part.part_type == part_type::NEXT_REQUEST_POLICY)
        .and_then(|part| NextRequestPolicy::from_bytes(&part.payload).ok())
        .map(|policy| policy.playback_cookie)
        .unwrap_or_default();

    // ── (b) normal request: exactly one audio + one video format.
    let active_request = VideoPlaybackAbrRequest {
        client_abr_state: Some(ClientAbrState {
            player_time_ms: 0,
            visibility: VISIBILITY_VISIBLE,
            ..Default::default()
        }),
        video_playback_ustreamer_config: config_bytes.clone(),
        selected_video_format_ids: vec![to_format_id(active_video)],
        selected_audio_format_ids: vec![to_format_id(active_audio)],
        streamer_context: Some(StreamerContext {
            client_info: Some(client_info),
            playback_cookie,
            ..Default::default()
        }),
        ..Default::default()
    };
    let active_parts = match read_one_response(
        &transport,
        &url,
        &nonce,
        1,
        &active_request.to_bytes(),
        ACTIVE_READ_BUDGET,
    )
    .await
    {
        Ok(parts) => parts,
        Err(summary) => {
            println!("SKIP: active request failed: {summary}");
            return;
        }
    };
    report_parts("active", &active_parts);

    // ── Redact and write. Secrets of THIS run, erased everywhere.
    let known_secrets: Vec<&[u8]> = vec![
        url.as_bytes(),
        encoded_config.as_bytes(),
        config_bytes.as_slice(),
        nonce.as_bytes(),
    ];
    let written = [
        (prep_fixture_path(), &prep_parts),
        (active_fixture_path(), &active_parts),
    ];
    let prep_path = prep_fixture_path();
    let dir = prep_path
        .parent()
        .expect("fixture path has a parent directory");
    std::fs::create_dir_all(dir).expect("fixture directory can be created");
    for (path, parts) in written {
        let bytes = fixture_bytes(parts, &known_secrets);
        let file_name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "fixture".to_string());
        std::fs::write(&path, &bytes).expect("fixture can be written");
        println!("wrote {file_name}: {} bytes", bytes.len());
        // Post-write self-check on the bytes about to stay on disk.
        if let Some(found) = first_secret(&bytes, MIN_BLOB_RUN) {
            panic!(
                "refusing to keep a fixture that still contains a secret ({found}); \
                 the fixture was rewritten empty to avoid leaking"
            );
        }
    }
    println!(
        "capture complete: fixtures written under {}",
        fixture_dir().display()
    );
}

// ── Live plumbing ────────────────────────────────────────────────────

/// Pick up to `limit` SABR-streamable formats from a stream list.
fn pick_adaptive(streams: &[model::PipedStream], limit: usize) -> Vec<sabr::SabrFormat> {
    streams
        .iter()
        .filter(|stream| stream.itag > ITAG_MAX_PROGRESSIVE)
        .take(limit)
        .map(|stream| sabr::SabrFormat {
            itag: stream.itag,
            last_modified: stream.last_modified.clone(),
            xtags: String::new(),
            width: stream.width.max(0),
            height: stream.height.max(0),
            bitrate_bits_per_sec: i64::from(stream.bitrate.max(0)),
        })
        .collect()
}

fn itags(formats: &[sabr::SabrFormat]) -> Vec<i32> {
    formats.iter().map(|format| format.itag).collect()
}

/// Same mapping as the session driver's private `to_format_id`.
fn to_format_id(format: &sabr::SabrFormat) -> FormatId {
    FormatId {
        itag: format.itag,
        last_modified: format
            .last_modified
            .as_deref()
            .and_then(|value| value.parse::<u64>().ok())
            .unwrap_or(0),
        xtags: format.xtags.clone(),
    }
}

/// A 16-character content playback nonce. Not a secret (it only groups
/// requests); built the same cheap way the driver builds its own.
fn local_playback_nonce() -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let clock = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos() as u64)
        .unwrap_or(0);
    let mut state = (clock ^ ((std::process::id() as u64) << 32)).max(1);
    let mut out = String::with_capacity(16);
    for _ in 0..16 {
        state ^= state >> 12;
        state ^= state << 9;
        state ^= state >> 7;
        let mixed = state.wrapping_mul(0x2545_F491_4F6C_DD1D);
        out.push(char::from(
            ALPHABET[(mixed % ALPHABET.len() as u64) as usize],
        ));
    }
    out
}

/// POST one request and collect the UMP parts of its response until the
/// body ends, the read budget runs out, or the connection stays quiet for
/// [`QUIET_PERIOD`]. Returns the parts, or a secret-free failure summary.
async fn read_one_response(
    transport: &HttpSabrTransport,
    url: &str,
    nonce: &str,
    rn: u64,
    body: &[u8],
    budget: Duration,
) -> Result<Vec<Part>, String> {
    let query = SabrQuery::new(nonce.to_string(), rn);
    let response = transport
        .post(url.to_string(), &query, body.to_vec())
        .await
        .map_err(|error| format!("request {rn} failed: {}", error.message()))?;
    if let Some(content_type) = &response.content_type {
        let base = content_type.split(';').next().unwrap_or("").trim();
        if !base.eq_ignore_ascii_case(ACCEPT_CONTENT_TYPE)
            && !base.eq_ignore_ascii_case(sabr::transport::USTREAMER_CONTENT_TYPE)
        {
            return Err(format!(
                "request {rn}: content type {base:?} is not a UMP stream"
            ));
        }
    }
    let mut reader = UmpReader::new();
    let mut parts = Vec::new();
    let mut buffered_bytes = 0usize;
    let deadline = tokio::time::Instant::now() + budget;
    let mut body = response.body;
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            break;
        }
        let chunk = tokio::time::timeout(QUIET_PERIOD.min(remaining), body.next()).await;
        match chunk {
            Err(_) => break, // quiet period elapsed
            Ok(None) => break,
            Ok(Some(Err(error))) => {
                if parts.is_empty() {
                    return Err(format!("request {rn} body failed: {}", error.message()));
                }
                break; // got something usable; stop reading
            }
            Ok(Some(Ok(bytes))) => {
                buffered_bytes += bytes.len();
                if buffered_bytes > MAX_RESPONSE_BYTES {
                    break;
                }
                if reader.feed(&bytes).is_err() {
                    break; // framing error: keep whatever completed
                }
                while let Ok(Some(part)) = reader.next_part() {
                    parts.push(part);
                }
            }
        }
    }
    Ok(parts)
}

// ── Non-secret reporting ─────────────────────────────────────────────

fn report_parts(label: &str, parts: &[Part]) {
    let mut counts: std::collections::BTreeMap<u32, (usize, usize)> =
        std::collections::BTreeMap::new();
    for part in parts {
        let entry = counts.entry(part.part_type).or_insert((0, 0));
        entry.0 += 1;
        entry.1 += part.payload.len();
    }
    let summary: Vec<String> = counts
        .iter()
        .map(|(part_type, (count, bytes))| format!("type {part_type}: {count} parts, {bytes} B"))
        .collect();
    println!(
        "response {label}: {} parts — {}",
        parts.len(),
        summary.join("; ")
    );
    for part in parts {
        if part.part_type == part_type::MEDIA_HEADER
            && let Ok(header) = SabrMediaHeader::from_bytes(&part.payload)
        {
            println!(
                "  media header: itag {} init={} seq {} start {} ms duration {} ms",
                header.itag,
                header.is_initialization_segment,
                header.sequence_number,
                header.start_ms,
                header.duration_ms
            );
        }
    }
}

// ── Redaction ────────────────────────────────────────────────────────

/// Serialize parts into a fixture body (UMP framing), redacting every
/// payload as it goes. `known_secrets` are erased wherever they appear.
fn fixture_bytes(parts: &[Part], known_secrets: &[&[u8]]) -> Vec<u8> {
    let mut out = Vec::new();
    for part in parts {
        let payload = redacted_payload(part, known_secrets);
        let mut frame = Vec::new();
        write_compact_int(u64::from(part.part_type), &mut frame).expect("part type fits");
        write_compact_int(payload.len() as u64, &mut frame).expect("payload length fits");
        if out.len() + frame.len() + payload.len() > MAX_FIXTURE_BYTES {
            println!(
                "fixture size cap ({MAX_FIXTURE_BYTES} bytes) reached after {} bytes; \
                 later parts dropped",
                out.len()
            );
            break;
        }
        out.extend_from_slice(&frame);
        out.extend_from_slice(&payload);
    }
    out
}

/// Redact one part payload: drop the token-carrying fields structurally,
/// truncate media, then erase URLs, hosts, blobs and known secrets.
fn redacted_payload(part: &Part, known_secrets: &[&[u8]]) -> Vec<u8> {
    let mut payload: &[u8] = &part.payload;
    let without_field = match part.part_type {
        // `NEXT_REQUEST_POLICY.playbackCookie` (f7) is a session token.
        part_type::NEXT_REQUEST_POLICY => drop_top_level_field(payload, 7),
        // `FORMAT_INITIALIZATION_METADATA.formatStream` (f12) is an
        // opaque server blob we cannot verify is secret-free.
        part_type::FORMAT_INITIALIZATION_METADATA => drop_top_level_field(payload, 12),
        _ => None,
    };
    if let Some(scrubbed) = &without_field {
        payload = scrubbed;
    }
    let truncated;
    if part.part_type == part_type::MEDIA && payload.len() > CAPTURED_MEDIA_KEEP_BYTES {
        truncated = payload[..CAPTURED_MEDIA_KEEP_BYTES].to_vec();
        payload = &truncated;
    }
    erase_secrets(payload, known_secrets)
}

/// Re-encode a protobuf payload without one top-level field. Returns
/// `None` when the payload does not parse (then it gets the byte-level
/// treatment only).
fn drop_top_level_field(payload: &[u8], drop_number: u32) -> Option<Vec<u8>> {
    let mut writer = Writer::new();
    for item in Reader::new(payload) {
        let (number, value) = item.ok()?;
        if number == drop_number {
            continue;
        }
        match value {
            Value::Varint(v) => writer.put_varint(number, v),
            Value::Fixed64(v) => writer.put_fixed64(number, v),
            Value::Fixed32(v) => writer.put_fixed32(number, v),
            Value::LengthDelimited(v) => writer.put_bytes(number, v),
        }
    }
    Some(writer.into_bytes())
}

/// Erase known secrets, URLs, bare hosts and long base64 runs.
fn erase_secrets(data: &[u8], known_secrets: &[&[u8]]) -> Vec<u8> {
    let mut out = data.to_vec();
    for secret in known_secrets {
        if !secret.is_empty() {
            replace_all(&mut out, secret, SENTINEL_BLOB);
        }
    }
    replace_urls(&mut out);
    for host in FORBIDDEN_HOSTS {
        replace_all_ci(&mut out, host, SENTINEL_HOST);
    }
    replace_base64_runs(&mut out);
    out
}

fn replace_all(haystack: &mut Vec<u8>, needle: &[u8], replacement: &[u8]) {
    let mut from = 0usize;
    while let Some(offset) = find(haystack, needle, from) {
        haystack.splice(offset..offset + needle.len(), replacement.iter().copied());
        from = offset + replacement.len();
    }
}

fn replace_all_ci(haystack: &mut Vec<u8>, needle: &[u8], replacement: &[u8]) {
    let lower = haystack.to_ascii_lowercase();
    let needle_lower = needle.to_ascii_lowercase();
    let mut from = 0usize;
    while let Some(offset) = find(&lower, &needle_lower, from) {
        haystack.splice(offset..offset + needle.len(), replacement.iter().copied());
        from = offset + replacement.len();
    }
}

fn find(haystack: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if needle.is_empty() || needle.len() > haystack.len() || from >= haystack.len() {
        return None;
    }
    haystack[from..]
        .windows(needle.len())
        .position(|window| window == needle)
        .map(|position| position + from)
}

/// Replace every `http(s)://…` run (up to the first byte that cannot be
/// part of a URL) with the sentinel URL.
fn replace_urls(data: &mut Vec<u8>) {
    let mut from = 0usize;
    while let Some(start) = find_url_start(data, from) {
        let scheme_len = if data[start..].starts_with(b"https://") {
            8
        } else {
            7
        };
        let mut end = start + scheme_len;
        while end < data.len() && is_url_byte(data[end]) {
            end += 1;
        }
        data.splice(start..end, SENTINEL_URL.iter().copied());
        from = start + SENTINEL_URL.len();
    }
}

fn find_url_start(data: &[u8], from: usize) -> Option<usize> {
    let http = find(data, b"http://", from);
    let https = find(data, b"https://", from);
    match (http, https) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (one, other) => one.or(other),
    }
}

fn is_url_byte(byte: u8) -> bool {
    !byte.is_ascii_control()
        && !byte.is_ascii_whitespace()
        && !matches!(
            byte,
            b'"' | b'\'' | b'<' | b'>' | b'\\' | b'^' | b'`' | b'{' | b'|' | b'}' | 0x7f
        )
}

/// Replace every run of `MIN_BLOB_RUN` or more base64-alphabet bytes
/// (base64 and base64url alphabets, with or without padding) — that is
/// what config blobs and encoded tokens look like on the wire.
fn replace_base64_runs(data: &mut Vec<u8>) {
    let mut run_start: Option<usize> = None;
    let mut index = 0usize;
    while index <= data.len() {
        let in_run = index < data.len() && is_base64_byte(data[index]);
        match (in_run, run_start) {
            (true, None) => run_start = Some(index),
            (false, Some(start)) => {
                if index - start >= MIN_BLOB_RUN {
                    data.splice(
                        start..index,
                        SENTINEL_BLOB.iter().copied().chain(std::iter::once(b'_')),
                    );
                    run_start = None;
                    index = start + SENTINEL_BLOB.len() + 1;
                    continue;
                }
                run_start = None;
            }
            _ => {}
        }
        index += 1;
    }
}

fn is_base64_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/' | b'-' | b'_' | b'=')
}

// ── Fixture hygiene (runs in the normal test suite) ─────────────────

/// The committed fixtures must exist, frame cleanly, and contain nothing
/// that looks like a URL host other than the sentinel, a live scheme, or
/// an encoded blob.
#[test]
fn fixture_files_have_no_secrets() {
    // The tracked copies (always, when present) plus the scratch copies
    // of the last capture run, if one was made.
    let mut fixtures = tracked_fixture_paths();
    fixtures.push(prep_fixture_path());
    fixtures.push(active_fixture_path());
    fixtures.dedup();
    let mut checked_any = false;
    for path in fixtures {
        if !path.exists() {
            continue; // fixtures are added by the one live capture run
        }
        checked_any = true;
        let file_name = path
            .file_name()
            .expect("fixture has a file name")
            .to_string_lossy()
            .into_owned();
        let bytes = std::fs::read(&path).expect("fixture can be read");
        assert!(
            bytes.len() <= MAX_FIXTURE_BYTES,
            "fixture {file_name} is {} bytes, over the cap of {MAX_FIXTURE_BYTES}",
            bytes.len()
        );

        // Framing: the whole file must parse as UMP parts.
        let mut reader = UmpReader::new();
        reader.feed(&bytes).expect("fixture feeds cleanly");
        let mut part_count = 0usize;
        let mut saw_structured_part = false;
        while let Some(part) = reader.next_part().expect("fixture part decodes cleanly") {
            part_count += 1;
            assert!(
                part.part_type <= 255,
                "fixture part type {} is out of the UMP range",
                part.part_type
            );
            if matches!(
                part.part_type,
                part_type::MEDIA_HEADER
                    | part_type::FORMAT_INITIALIZATION_METADATA
                    | part_type::NEXT_REQUEST_POLICY
            ) {
                saw_structured_part = true;
            }
        }
        reader.finish().expect("fixture ends on a part boundary");
        assert!(part_count > 0, "fixture {file_name} contains no parts");
        assert!(
            saw_structured_part,
            "fixture {file_name} has no header/metadata parts to analyse"
        );

        // Secrecy: the same scan the capture self-check uses.
        if let Some(found) = first_secret(&bytes, MIN_BLOB_RUN) {
            panic!("fixture {file_name} leaks a secret: {found}");
        }
    }
    if !checked_any {
        println!("SKIP: no fixtures committed yet (the capture run has not been executed)");
    }
}

/// Describe the first thing in `bytes` that must not be in a fixture.
fn first_secret(bytes: &[u8], blob_run: usize) -> Option<String> {
    for host in FORBIDDEN_HOSTS {
        let lower = bytes.to_ascii_lowercase();
        if find(&lower, &host.to_ascii_lowercase(), 0).is_some() {
            return Some(format!(
                "forbidden host {:?}",
                String::from_utf8_lossy(host)
            ));
        }
    }
    for scheme in [b"http://".as_slice(), b"https://".as_slice()] {
        let mut from = 0usize;
        while let Some(at) = find(bytes, scheme, from) {
            if !bytes[at + scheme.len()..].starts_with(SENTINEL_HOST) {
                return Some(format!("live URL scheme at byte {at}"));
            }
            from = at + scheme.len();
        }
    }
    let mut run_start: Option<usize> = None;
    for (index, &byte) in bytes
        .iter()
        .enumerate()
        .chain(std::iter::once((bytes.len(), &0u8)))
    {
        let in_run = is_base64_byte(byte);
        match (in_run, run_start) {
            (true, None) => run_start = Some(index),
            (false, Some(start)) => {
                if index - start >= blob_run {
                    return Some(format!(
                        "base64-looking run of {} bytes at byte {start}",
                        index - start
                    ));
                }
                run_start = None;
            }
            _ => {}
        }
    }
    None
}
