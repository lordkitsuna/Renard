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
        let mime = stream.mime_type.clone().unwrap_or_default();
        assert!(!mime.contains(';'), "mime {mime} has no parameters");
        let codec = stream.codec.clone().unwrap_or_default();
        assert!(
            !codec.is_empty(),
            "itag {itag} has a codec",
            itag = stream.itag
        );
    }
    if let Some(stream) = streams.audio_streams.iter().find(|s| s.itag == 140) {
        let codec = stream.codec.as_deref().expect("itag 140 has a codec");
        assert!(
            codec.starts_with("mp4a."),
            "itag 140 codec is {codec}, expected mp4a.*"
        );
        assert_eq!(stream.format.as_deref(), Some("M4A"), "itag 140 format");
    }
}
