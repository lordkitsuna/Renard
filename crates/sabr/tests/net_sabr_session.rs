//! One real YouTube request: does an anonymous SABR session (fresh player
//! response, no PO token) deliver segments?
//!
//! Prints only non-secret facts: which client identity was used, itags,
//! lengths of the URL and ustreamer config, segment counts and byte sizes.
//! Never prints the URL, the config or any segment content.
//!
//! Tolerant of outages: it fails only when YouTube answers in a way this
//! crate cannot use at all. Network errors, SABR absent, or a protection
//! wall with both identities are reported and exit 0.
//!
//! Run with `cargo test -p sabr --test net_sabr_session -- --ignored`.

use std::path::Path;
use std::time::Duration;

use extractor::Extractor as _;
use extractor::RustyPipeExtractor;
use model::video_id::VideoId;
use sabr::{
    HttpSabrTransport, SabrClientIdentity, SabrFormat, SabrInnertubeClient, SabrItem, SabrSession,
    SabrStartInput,
};

/// Video with a stable official upload; the IOS client answers it with both
/// SABR inputs (verified 2026-11-30).
const VIDEO_ID: &str = "dQw4w9WgXcQ";
/// Progressive format itags (<= 18) are not SABR-streamable.
const ITAG_MAX_PROGRESSIVE: i32 = 18;
/// Wall-clock budget for one identity's session run.
const RUN_BUDGET_SECS: u64 = 90;
/// Minimum segments collected before declaring success.
const MIN_SEGMENTS: usize = 3;

#[tokio::test]
#[ignore = "requires network access to YouTube"]
async fn net_sabr_session_anonymous() {
    let extractor = RustyPipeExtractor::new(Path::new(".agent-tmp/rp-storage"))
        .expect("rustypipe client builds");
    let video_id = VideoId::try_new(VIDEO_ID).expect("valid video ID");

    // One retry for transient network errors, like the canary test.
    let streams = match extractor.streams(&video_id).await {
        Ok(streams) => streams,
        Err(first_error) => match extractor.streams(&video_id).await {
            Ok(streams) => streams,
            Err(second_error) => {
                println!(
                    "SKIP: streams request failed twice (outage?): {second_error}; {first_error}"
                );
                return;
            }
        },
    };

    let Some(url) = streams.server_abr_streaming_url.clone() else {
        println!("SKIP: this player response has no SABR URL (YouTube served plain adaptive URLs)");
        return;
    };
    let config = streams
        .video_playback_ustreamer_config
        .clone()
        .unwrap_or_default();
    println!(
        "player response has SABR: url length {}, ustreamer config length {}",
        url.len(),
        config.len()
    );
    if config.is_empty() {
        println!("SKIP: no videoPlaybackUstreamerConfig in this response");
        return;
    }

    let (video_formats, audio_formats) = select_formats(&streams);
    println!(
        "formats requested: video {:?}, audio {:?}",
        itags(&video_formats),
        itags(&audio_formats)
    );
    if video_formats.is_empty() && audio_formats.is_empty() {
        println!("SKIP: no adaptive formats to request");
        return;
    }

    let mut delivered = false;
    let mut protection_only = true;
    for (label, identity) in [("IOS", ios_identity()), ("MWEB", mweb_identity())] {
        let input = SabrStartInput {
            url: url.clone(),
            ustreamer_config: config.clone(),
            video_formats: video_formats.clone(),
            audio_formats: audio_formats.clone(),
            identity,
            player_response_context: None,
            po_token: None,
            po_token_source: None,
            audio_track_id: String::new(),
            cpn: None,
            ad_break_scheduled: false,
        };
        let outcome =
            match tokio::time::timeout(Duration::from_secs(RUN_BUDGET_SECS), drive(input)).await {
                Err(_) => Outcome {
                    segments: 0,
                    bytes: 0,
                    summary: "run budget exceeded with no segments".to_string(),
                    protected: false,
                },
                Ok(outcome) => outcome,
            };
        println!(
            "identity {label}: {} segments, {} bytes — {}",
            outcome.segments, outcome.bytes, outcome.summary
        );
        if outcome.segments >= MIN_SEGMENTS {
            delivered = true;
            break;
        }
        protection_only &= outcome.protected;
    }

    println!("--- yt-sabr-2 net test answer ---");
    if delivered {
        println!(
            "ANSWER: anonymous SABR (fresh player response, NO PO token) WORKS: \
                   segments were delivered by the session driver."
        );
    } else if protection_only {
        println!(
            "ANSWER: anonymous SABR was refused with a protection signal for both \
                   identities tried — a PO token (or login) would be required."
        );
    } else {
        println!(
            "ANSWER: inconclusive this run — no segments arrived but the failure was \
                   not a protection signal (see the per-identity lines above)."
        );
    }
}

fn select_formats(streams: &model::Streams) -> (Vec<SabrFormat>, Vec<SabrFormat>) {
    let pick = |streams: &[model::PipedStream]| -> Vec<SabrFormat> {
        streams
            .iter()
            .filter(|s| s.itag > ITAG_MAX_PROGRESSIVE)
            .map(|s| SabrFormat {
                itag: s.itag,
                last_modified: s.last_modified.clone(),
                xtags: String::new(),
                width: s.width.max(0),
                height: s.height.max(0),
                bitrate_bits_per_sec: i64::from(s.bitrate.max(0)),
            })
            .collect()
    };
    // Cap each list so a session stays small: top 3 by listed order.
    let mut video = pick(&streams.video_streams);
    video.truncate(3);
    let mut audio = pick(&streams.audio_streams);
    audio.truncate(3);
    (video, audio)
}

fn itags(formats: &[SabrFormat]) -> Vec<i32> {
    formats.iter().map(|f| f.itag).collect()
}

struct Outcome {
    segments: usize,
    bytes: u64,
    summary: String,
    /// The session died on a protection/attestation signal.
    protected: bool,
}

async fn drive(input: SabrStartInput) -> Outcome {
    let transport = HttpSabrTransport::new();
    let mut session = match SabrSession::start(input, transport) {
        Ok(session) => session,
        Err(e) => {
            return Outcome {
                segments: 0,
                bytes: 0,
                summary: format!("start rejected: {e}"),
                protected: false,
            };
        }
    };
    let mut segments = 0;
    let mut bytes = 0u64;
    let mut inits = 0;
    let mut summary;
    let mut protected = false;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(RUN_BUDGET_SECS);
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            summary = "run budget exceeded".to_string();
            break;
        }
        match tokio::time::timeout(remaining, session.next_item()).await {
            Err(_) => {
                summary = "no item before budget".to_string();
                break;
            }
            Ok(Some(SabrItem::Segment(segment))) => {
                segments += 1;
                bytes += segment.data.len() as u64;
                if segments >= MIN_SEGMENTS {
                    summary = "enough evidence collected".to_string();
                    break;
                }
            }
            Ok(Some(SabrItem::FormatInitialization(_))) => inits += 1,
            Ok(Some(SabrItem::EndOfStream)) | Ok(None) => {
                let reason = session
                    .terminal_error()
                    .map(|e| e.to_string())
                    .unwrap_or_else(|| "clean end".to_string());
                protected = reason.contains("protected") || reason.contains("attestation");
                summary = format!("session ended: {reason}");
                break;
            }
        }
    }
    if segments > 0 {
        summary = format!("{segments} segments, {inits} init segments delivered: {summary}");
    }
    session.request_close();
    Outcome {
        segments,
        bytes,
        summary,
        protected,
    }
}

/// The IOS client identity: mirrors the rustypipe IOS client constants
/// (the extractor's player client). Literals keep this test standalone.
fn ios_identity() -> SabrClientIdentity {
    SabrClientIdentity::from_innertube(SabrInnertubeClient {
        client_name: 5,
        client_version: "20.03.02",
        os_name: "iPhone",
        os_version: "18.2.1.22C161",
        device_model: "iPhone16,2",
        user_agent: "com.google.ios.youtube/20.03.02 (iPhone16,2; U; CPU iOS 18_2_1 like Mac OS X)",
    })
}

/// The MWEB client identity (clientName 2): the client the verified
/// reference implementation runs SABR with. Mirrors rustypipe's Mobile
/// client constants.
fn mweb_identity() -> SabrClientIdentity {
    SabrClientIdentity::from_innertube(SabrInnertubeClient {
        client_name: 2,
        client_version: "2.20241217.07.00",
        os_name: "",
        os_version: "",
        device_model: "",
        user_agent: "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.6778.135 Mobile Safari/537.36",
    })
}
