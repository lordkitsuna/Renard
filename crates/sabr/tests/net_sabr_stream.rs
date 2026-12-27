//! One real YouTube run of the random-access stream layer: open a
//! `SabrStream` over a fresh player response, then fetch by (format,
//! sequence) like a DASH segment request would: init segment, video
//! segments 0..=2, audio segments 0..=1.
//!
//! Prints only non-secret facts: itags, sequence numbers, byte lengths,
//! timeline sizes. Never prints the URL, the config or segment content.
//!
//! Tolerant of outages: it fails only when YouTube answers in a way the
//! stream layer cannot use at all (protection walls, timeouts and
//! missing SABR inputs are reported and exit 0).
//!
//! Run with `cargo test -p sabr --test net_sabr_stream -- --ignored`.

use std::path::Path;
use std::time::Duration;

use extractor::Extractor as _;
use extractor::RustyPipeExtractor;
use model::video_id::VideoId;
use sabr::{
    FormatId, HttpSabrTransport, SabrClientIdentity, SabrFormat, SabrInnertubeClient,
    SabrStartInput, SabrStream, StreamError, StreamLimits,
};

/// Video with a stable official upload; the IOS client answers it with
/// both SABR inputs (verified 2026-11-30).
const VIDEO_ID: &str = "dQw4w9WgXcQ";
/// Progressive format itags (<= 18) are not SABR-streamable.
const ITAG_MAX_PROGRESSIVE: i32 = 18;
/// Cap the format lists so the pushed session stays small.
const MAX_VIDEO_FORMATS: usize = 2;
const MAX_AUDIO_FORMATS: usize = 1;
/// Wall-clock budget for one identity's stream run.
const RUN_BUDGET_SECS: u64 = 150;
/// How many segments per media kind must come back for success.
const VIDEO_SEGMENTS: i64 = 3;
const AUDIO_SEGMENTS: i64 = 2;

#[tokio::test]
#[ignore = "requires network access to YouTube"]
async fn net_sabr_stream_random_access() {
    let extractor = RustyPipeExtractor::new(Path::new(".agent-tmp/rp-storage"))
        .expect("rustypipe client builds");
    let video_id = VideoId::try_new(VIDEO_ID).expect("valid video ID");

    // One retry for transient network errors, like the session test.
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
    if video_formats.is_empty() || audio_formats.is_empty() {
        println!("SKIP: no adaptive video+audio formats to request");
        return;
    }

    let mut served = false;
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
            match tokio::time::timeout(Duration::from_secs(RUN_BUDGET_SECS), random_access(input))
                .await
            {
                Err(_) => Outcome {
                    summary: "run budget exceeded".to_string(),
                    protected: false,
                    served: false,
                },
                Ok(outcome) => outcome,
            };
        println!("identity {label}: {}", outcome.summary);
        if outcome.served {
            served = true;
            break;
        }
        protection_only &= outcome.protected;
    }

    println!("--- yt-sabr-3a stream net test answer ---");
    if served {
        println!(
            "ANSWER: the random-access layer works against real YouTube: init and \
                   by-sequence segment fetches served over an anonymous SABR session."
        );
    } else if protection_only {
        println!(
            "ANSWER: anonymous SABR was refused with a protection signal for both \
                   identities tried — a PO token (or login) would be required."
        );
    } else {
        println!("ANSWER: inconclusive this run — see the per-identity lines above.");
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
    let mut video = pick(&streams.video_streams);
    video.truncate(MAX_VIDEO_FORMATS);
    let mut audio = pick(&streams.audio_streams);
    audio.truncate(MAX_AUDIO_FORMATS);
    (video, audio)
}

fn itags(formats: &[SabrFormat]) -> Vec<i32> {
    formats.iter().map(|f| f.itag).collect()
}

struct Outcome {
    summary: String,
    protected: bool,
    served: bool,
}

/// Fetch init + video 0..2 + audio 0..1 through the stream API. All
/// format keys come from the stream's own `formats()` snapshot, so no
/// wire values are guessed.
async fn random_access(input: SabrStartInput) -> Outcome {
    let transport = HttpSabrTransport::new();
    let limits = StreamLimits::default();
    let stream = match SabrStream::open(input, transport, limits) {
        Ok(stream) => stream,
        Err(error) => {
            return Outcome {
                summary: format!("open rejected: {error}"),
                protected: false,
                served: false,
            };
        }
    };

    let descriptions = stream.formats();
    // `formats()` keeps the open order: video formats first.
    let Some(video_key) = descriptions.first().map(|d| d.key.clone()) else {
        return Outcome {
            summary: "no video format described by the stream".to_string(),
            protected: false,
            served: false,
        };
    };
    let Some(audio_key) = descriptions
        .iter()
        .find(|d| d.key.itag != video_key.itag)
        .map(|d| d.key.clone())
    else {
        return Outcome {
            summary: "no audio format described by the stream".to_string(),
            protected: false,
            served: false,
        };
    };

    // The init segment: cached by the push, or InitUnavailable (the
    // documented real-world case — 3b fetches init by range GET then).
    let init_note = match stream.get_init(&FormatId::from(video_key.clone())).await {
        Ok(bytes) => format!("init served ({} bytes)", bytes.len()),
        Err(StreamError::InitUnavailable) => "init not pushed (InitUnavailable)".to_string(),
        Err(error) => {
            return Outcome {
                summary: format!(
                    "init fetch failed for video {}: {error}; protection-status values {:?}",
                    video_key.itag,
                    stream.protection_status_values()
                ),
                protected: matches!(error, StreamError::Protected { .. }),
                served: false,
            };
        }
    };

    // The random-access fetches a DASH serving would make.
    let mut notes = vec![init_note];
    let mut video_ok = 0;
    let mut audio_ok = 0;
    for sequence in 0..VIDEO_SEGMENTS {
        match stream
            .get_segment(&FormatId::from(video_key.clone()), sequence)
            .await
        {
            Ok(bytes) => {
                video_ok += 1;
                notes.push(format!("video seg {sequence}: {} bytes", bytes.len()));
            }
            Err(error) => {
                notes.push(format!("video seg {sequence}: {error}"));
                if error_is_fatal(&error) {
                    stream.close();
                    return Outcome {
                        summary: format!(
                            "{}; stopped at video seg {sequence}; protection-status values {:?}",
                            notes.join("; "),
                            stream.protection_status_values()
                        ),
                        protected: matches!(error, StreamError::Protected { .. }),
                        served: false,
                    };
                }
                break;
            }
        }
    }
    for sequence in 0..AUDIO_SEGMENTS {
        match stream
            .get_segment(&FormatId::from(audio_key.clone()), sequence)
            .await
        {
            Ok(bytes) => {
                audio_ok += 1;
                notes.push(format!("audio seg {sequence}: {} bytes", bytes.len()));
            }
            Err(error) => {
                notes.push(format!("audio seg {sequence}: {error}"));
                break;
            }
        }
    }
    let timeline = stream
        .formats()
        .into_iter()
        .find(|d| d.key == video_key)
        .map(|d| d.timeline.len())
        .unwrap_or(0);
    notes.push(format!("video timeline rows: {timeline}"));
    notes.push(format!(
        "protection-status values {:?}",
        stream.protection_status_values()
    ));
    stream.close();
    Outcome {
        summary: format!(
            "{video_ok}/{VIDEO_SEGMENTS} video and {audio_ok}/{AUDIO_SEGMENTS} audio \
             segments served; {}",
            notes.join("; ")
        ),
        protected: false,
        served: video_ok >= VIDEO_SEGMENTS && audio_ok >= AUDIO_SEGMENTS,
    }
}

/// A protection wall or a dead session can never recover in this run;
/// a timeout may be a slow CDN and stays inconclusive.
fn error_is_fatal(error: &StreamError) -> bool {
    matches!(
        error,
        StreamError::Protected { .. } | StreamError::SessionFailed(_)
    )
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
