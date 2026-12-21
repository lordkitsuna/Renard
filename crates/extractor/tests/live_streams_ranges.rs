//! Stream URLs must serve the whole file, not just the start (network).
//!
//! YouTube cut IOS-client URLs off after about the first minute (2026-12):
//! byte ranges past that answered 403, so seeking and long playback died.
//! Run with `cargo test -p extractor -- --ignored net_`.

use std::path::Path;

use extractor::Extractor;
use extractor::RustyPipeExtractor;
use model::video_id::VideoId;

/// Big Buck Bunny (10 min).
const VIDEO: &str = "aqz-KE-bpKQ";

#[tokio::test]
#[ignore = "network"]
async fn net_plain_stream_urls_serve_the_whole_file() {
    let extractor = RustyPipeExtractor::new(Path::new(".agent-tmp/rp-storage"))
        .expect("rustypipe client builds");
    let id = VideoId::try_new(VIDEO).expect("valid id");
    let streams = extractor.streams(&id).await.expect("streams");
    let stream = streams
        .video_streams
        .iter()
        .filter(|s| s.video_only && s.url.is_some() && s.content_length > 0)
        .max_by_key(|s| s.content_length)
        .expect("a video-only stream with a size");
    let url = stream.url.as_deref().expect("url");
    let len = stream.content_length;
    let client = reqwest::Client::new();
    for (start, label) in [
        (0, "start"),
        (len * 3 / 4, "three quarters"),
        (len - 100, "end"),
    ] {
        let response = client
            .get(url)
            .header("Range", format!("bytes={start}-{}", start + 99))
            .send()
            .await
            .expect("request");
        assert_eq!(
            response.status().as_u16(),
            206,
            "the {label} of the file must be served (itag {})",
            stream.itag
        );
    }
}
