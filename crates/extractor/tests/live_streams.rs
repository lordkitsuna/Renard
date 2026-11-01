//! End-to-end test against YouTube (network access required).
//!
//! Run with `cargo test -p extractor -- --ignored`.

use std::path::Path;

use extractor::Extractor;
use extractor::RustyPipeExtractor;
use model::video_id::VideoId;

#[tokio::test]
#[ignore = "requires network access to YouTube"]
async fn streams_for_known_video() {
    let extractor = RustyPipeExtractor::new(Path::new(".agent-tmp/rp-storage"))
        .expect("rustypipe client builds");
    let video_id = VideoId::try_new("dQw4w9WgXcQ").expect("valid video ID");

    let streams = extractor.streams(&video_id).await.expect("streams fetched");

    assert!(streams.title.is_some(), "title is set");
    assert!(!streams.audio_streams.is_empty(), "audio streams present");
    assert!(!streams.video_streams.is_empty(), "video streams present");
    for stream in streams.audio_streams.iter().chain(&streams.video_streams) {
        assert!(
            stream.itag > 0,
            "itag {itag} is positive",
            itag = stream.itag
        );
        assert!(stream.url.is_some(), "stream has a URL");
    }
}
