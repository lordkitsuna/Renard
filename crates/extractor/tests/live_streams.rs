//! End-to-end test against YouTube (network access required).
//!
//! Run with `cargo test -p extractor -- --ignored`.

use std::path::Path;

use extractor::Extractor;
use extractor::RustyPipeExtractor;
use model::video_id::VideoId;

#[tokio::test]
#[ignore = "requires network access to YouTube"]
async fn net_streams_for_known_video() {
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
    assert!(
        streams
            .description
            .as_deref()
            .is_some_and(|d| !d.is_empty()),
        "description is set"
    );
    assert!(streams.likes > 0, "likes {likes}", likes = streams.likes);
    assert!(
        streams.uploaded > 1_200_000_000_000,
        "uploaded {uploaded} is epoch milliseconds",
        uploaded = streams.uploaded
    );
    assert!(
        streams.upload_date.is_some(),
        "upload date {date:?} is set",
        date = streams.upload_date.as_ref()
    );
    assert!(streams.uploader_avatar.is_some(), "uploader avatar is set");
    assert!(
        !streams.related_streams.is_empty(),
        "related streams present"
    );
    for item in &streams.related_streams {
        let url = item.url.clone().unwrap_or_default();
        assert!(
            url.starts_with("/watch?v="),
            "related url {url} starts with /watch?v="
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

/// "SINGULARITY" (Blender Studio and Blender): a collaboration video, whose
/// owner block has no `title`, only an `attributedTitle` and an avatar stack.
#[tokio::test]
#[ignore = "requires network access to YouTube"]
async fn net_streams_collaboration_video_names_its_uploader() {
    let extractor = RustyPipeExtractor::new(Path::new(".agent-tmp/rp-storage"))
        .expect("rustypipe client builds");
    let video_id = VideoId::try_new("l5OZu-IrXpw").expect("valid video ID");
    let streams = extractor
        .streams(&video_id)
        .await
        .expect("a collaboration video loads");
    let uploader = streams.uploader.unwrap_or_default();
    assert!(
        uploader.contains("Blender Studio"),
        "the collaborators are the uploader: {uploader}"
    );
    assert!(
        streams.uploader_avatar.is_some_and(|a| !a.is_empty()),
        "the first collaborator's avatar is the uploader avatar"
    );
    assert_eq!(
        streams.uploader_url.as_deref(),
        Some("/channel/UCz75RVbH8q2jdBJ4SnwuZZQ"),
        "the uploader links the first collaborator"
    );
}
