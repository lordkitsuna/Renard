//! SABR canary test against YouTube (network access required).
//!
//! Fails the day YouTube stops giving our rustypipe client order (Ios, Tv,
//! no botguard) plain-URL adaptive streams. When it fails, implement
//! server-side SABR (see PLAN.md 5d-3): rustypipe-botguard for PO tokens,
//! vendored-rustypipe SABR parsing, and a SABR->byte-range bridge in the
//! proxy. Never run Google BotGuard in viewers' browsers.
//!
//! Run with `cargo test -p extractor --test live_sabr_canary -- --ignored`.

use std::path::Path;

use extractor::Extractor;
use extractor::RustyPipeExtractor;
use model::streams::{PipedStream, Streams};
use model::video_id::VideoId;

/// Long-lived official upload used as the third canary target.
/// "PSY - GANGNAM STYLE(강남스타일) M/V" (official PSY channel, 2012).
const THIRD_VIDEO_ID: &str = "9bZkp7q19f0";

/// Fetches streams, tolerating a single transient network error with one
/// retry; panics only when both attempts fail.
async fn fetch_streams(extractor: &RustyPipeExtractor, video: &str, video_id: &VideoId) -> Streams {
    match extractor.streams(video_id).await {
        Ok(streams) => streams,
        Err(first_error) => match extractor.streams(video_id).await {
            Ok(streams) => streams,
            Err(second_error) => panic!(
                "SABR CANARY: {video}: extractor failed twice: {first_error}; {second_error}"
            ),
        },
    }
}

/// Asserts one canary video still yields plain-URL adaptive streams.
fn assert_plain_adaptive_streams(video: &str, streams: &Streams) {
    let adaptive: Vec<&PipedStream> = streams
        .video_streams
        .iter()
        .filter(|stream| stream.video_only)
        .collect();
    assert!(
        !adaptive.is_empty(),
        "SABR CANARY: {video}: no adaptive video stream with byte ranges ({} video streams total)",
        streams.video_streams.len()
    );
    for stream in &adaptive {
        assert!(
            stream.url.as_deref().is_some_and(|url| !url.is_empty()),
            "SABR CANARY: {video}: itag {} adaptive video stream has no plain URL",
            stream.itag
        );
        assert!(
            stream.init_start <= stream.init_end,
            "SABR CANARY: {video}: itag {} init range {}-{} is inverted",
            stream.itag,
            stream.init_start,
            stream.init_end
        );
        assert!(
            stream.index_start <= stream.index_end,
            "SABR CANARY: {video}: itag {} index range {}-{} is inverted",
            stream.itag,
            stream.index_start,
            stream.index_end
        );
    }
    assert!(
        streams.audio_streams.iter().any(|stream| {
            stream.url.as_deref().is_some_and(|url| !url.is_empty())
                && stream.init_start <= stream.init_end
                && stream.index_start <= stream.index_end
        }),
        "SABR CANARY: {video}: no audio stream with a plain URL and valid init/index ranges"
    );
    let max_height = streams
        .video_streams
        .iter()
        .map(|stream| stream.height)
        .max()
        .unwrap_or(0);
    assert!(
        max_height >= 720,
        "SABR CANARY: {video}: max video height {max_height}px is below 720p"
    );
    println!(
        "SABR CANARY ok {video}: {} adaptive video streams, {} audio streams, max height {max_height}px",
        adaptive.len(),
        streams.audio_streams.len()
    );
    // Informational: the vendored rustypipe now exposes the SABR inputs
    // (patch 8). YouTube decides per response whether to send them, so this
    // only prints what the player returned.
    match &streams.server_abr_streaming_url {
        Some(url) => println!(
            "SABR INFO {video}: serverAbrStreamingUrl present ({} bytes), ustreamer config: {}",
            url.len(),
            streams.video_playback_ustreamer_config.is_some()
        ),
        None => println!("SABR INFO {video}: no SABR inputs in this player response"),
    }
}

#[tokio::test]
#[ignore = "requires network access to YouTube"]
async fn net_sabr_canary_plain_adaptive_streams_available() {
    let extractor = RustyPipeExtractor::new(Path::new(".agent-tmp/rp-storage"))
        .expect("rustypipe client builds");

    for video in ["dQw4w9WgXcQ", "JGwWNGJdvx8", THIRD_VIDEO_ID] {
        let video_id = VideoId::try_new(video).expect("valid video ID");
        let streams = fetch_streams(&extractor, video, &video_id).await;
        assert_plain_adaptive_streams(video, &streams);
    }
}
