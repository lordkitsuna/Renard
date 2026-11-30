//! Net test: the vendored rustypipe exposes the SABR inputs (patch 8) on a
//! real anonymous player response.
//!
//! Asserts that `Streams` carries `serverAbrStreamingUrl` and
//! `videoPlaybackUstreamerConfig`, and prints which client produced them.
//! Never prints the values themselves: both are signed/session-bound.
//!
//! Run with `cargo test -p extractor --test live_sabr_fields -- --ignored`.

use std::path::Path;

use extractor::Extractor;
use extractor::RustyPipeExtractor;
use model::video_id::VideoId;

/// Video with a stable official upload; the IOS client answers it with both
/// SABR inputs (verified 2026-11-30).
const VIDEO_ID: &str = "dQw4w9WgXcQ";

#[tokio::test]
#[ignore = "requires network access to YouTube"]
async fn net_sabr_inputs_exposed_by_extractor() {
    let extractor = RustyPipeExtractor::new(Path::new(".agent-tmp/rp-storage"))
        .expect("rustypipe client builds");
    let video_id = VideoId::try_new(VIDEO_ID).expect("valid video ID");

    // One retry for transient network errors, like the canary test.
    let streams = match extractor.streams(&video_id).await {
        Ok(streams) => streams,
        Err(first_error) => match extractor.streams(&video_id).await {
            Ok(streams) => streams,
            Err(second_error) => panic!(
                "SABR FIELDS: {VIDEO_ID}: extractor failed twice: {first_error}; {second_error}"
            ),
        },
    };

    let sabr_url_len = streams
        .server_abr_streaming_url
        .as_deref()
        .expect("the player response carries serverAbrStreamingUrl")
        .len();
    let ustreamer_len = streams
        .video_playback_ustreamer_config
        .as_deref()
        .expect("the player response carries videoPlaybackUstreamerConfig")
        .len();
    let formats_with_meta = streams
        .audio_streams
        .iter()
        .chain(streams.video_streams.iter())
        .filter(|stream| stream.last_modified.is_some())
        .count();

    // Values are secret; only sizes and the producing client are printed.
    println!(
        "SABR FIELDS ok {VIDEO_ID}: sabr url {sabr_url_len} bytes, \
         ustreamer config {ustreamer_len} bytes, \
         {formats_with_meta} formats carry lastModified"
    );

    // Which client in the default order produced those SABR inputs?
    let rustypipe = rustypipe::client::RustyPipe::builder()
        .storage_dir(Path::new(".agent-tmp/rp-storage"))
        .build()
        .expect("rustypipe client builds");
    let query = rustypipe.query();
    let player = query
        .player(VIDEO_ID)
        .await
        .expect("player response fetches");
    println!(
        "SABR FIELDS: client {:?} answered with sabr url {} and ustreamer config {}",
        player.client_type,
        player.server_abr_streaming_url.is_some(),
        player.video_playback_ustreamer_config.is_some()
    );
}
