//! Diagnostic: does rustypipe return playable streams for the given video IDs?
//!
//! Fetches the player for each ID (default: Rick Astley + a second known video),
//! prints stream counts and manifest presence, then ranged-GETs the best audio
//! and best video-only URLs. Prints `OVERALL: PASS` only if every video yields
//! a player and both ranged GETs return 200/206 with a non-empty body.

use std::env::args;
use std::error::Error;
use std::path::Path;

use reqwest::Client;
use reqwest::StatusCode;
use rustypipe::client::RustyPipe;
use rustypipe::client::RustyPipeQuery;

const DEFAULT_IDS: &[&str] = &["dQw4w9WgXcQ", "jNQXAC9IVRw"];

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let rustypipe = RustyPipe::builder()
        .storage_dir(Path::new(".agent-tmp/rp-storage"))
        .build()?;
    let query = rustypipe.query();
    let http = Client::new();

    let mut ids: Vec<String> = args().skip(1).collect();
    if ids.is_empty() {
        ids = DEFAULT_IDS.iter().map(|id| (*id).to_owned()).collect();
    }

    let mut all_ok = true;
    for id in &ids {
        all_ok = check(&query, &http, id).await && all_ok;
    }

    if all_ok {
        println!("OVERALL: PASS");
    } else {
        println!("OVERALL: FAIL");
    }
    Ok(())
}

async fn check(query: &RustyPipeQuery, http: &Client, id: &str) -> bool {
    let player = match query.player(id).await {
        Ok(player) => player,
        Err(e) => {
            println!("{id}: FAIL player error: {e}");
            return false;
        }
    };

    let muxed = player.video_streams.len();
    let video_only = player.video_only_streams.len();
    let audio = player.audio_streams.len();
    println!(
        "{id}: client={:?} streams muxed={muxed} video_only={video_only} audio={audio} \
         hls={} dash={}",
        player.client_type,
        player.hls_manifest_url.is_some(),
        player.dash_manifest_url.is_some(),
    );

    let Some(best_audio) = player.audio_streams.iter().max_by_key(|s| s.bitrate) else {
        println!("{id}: FAIL no audio streams");
        return false;
    };
    let Some(best_video_only) = player.video_only_streams.iter().max_by_key(|s| s.bitrate) else {
        println!("{id}: FAIL no video-only streams");
        return false;
    };

    let audio_ok = ranged_get(
        http,
        &format!("{id} best audio itag={}", best_audio.itag),
        &best_audio.url,
    )
    .await;
    let video_ok = ranged_get(
        http,
        &format!("{id} best video itag={}", best_video_only.itag),
        &best_video_only.url,
    )
    .await;
    audio_ok && video_ok
}

async fn ranged_get(http: &Client, label: &str, url: &str) -> bool {
    let Ok(response) = http.get(url).header("range", "bytes=0-65535").send().await else {
        println!("{label}: FAIL request error");
        return false;
    };
    let status = response.status();
    let Ok(body) = response.bytes().await else {
        println!("{label}: FAIL body read error");
        return false;
    };
    let ok = matches!(status, StatusCode::OK | StatusCode::PARTIAL_CONTENT) && !body.is_empty();
    println!("{label}: status={status} bytes={} ok={ok}", body.len());
    ok
}
