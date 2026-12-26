use super::*;
use rustypipe::model::{
    AudioStream, Chapter, Frameset, Subtitle as RustySubtitle, Thumbnail, VideoItem, VideoPlayer,
    VideoStream,
};

fn video_stream() -> VideoStream {
    let json = serde_json::json!({
        "url": "https://example.com/video.mp4",
        "itag": 137,
        "bitrate": 4_000_000,
        "average_bitrate": 3_900_000,
        "size": 50_000_000,
        "index_range": { "start": 524, "end": 12_000 },
        "init_range": { "start": 0, "end": 523 },
        "duration_ms": 121_052,
        "width": 1920,
        "height": 1080,
        "fps": 30,
        "quality": "1080p",
        "hdr": false,
        "mime": "video/mp4; codecs=\"avc1.640028\"",
        "format": "mp4",
        "codec": "avc1",
        "drm_track_type": null,
        "drm_systems": []
    });
    serde_json::from_value(json).expect("valid video stream JSON")
}

fn audio_stream() -> AudioStream {
    let json = serde_json::json!({
        "url": "https://example.com/audio.m4a",
        "itag": 140,
        "bitrate": 130_000,
        "average_bitrate": 128_000,
        "size": 1_600_000,
        "index_range": null,
        "init_range": { "start": 0, "end": 704 },
        "duration_ms": 121_052,
        "mime": "audio/mp4; codecs=\"mp4a.40.2\"",
        "format": "m4a",
        "codec": "mp4a",
        "channels": 2,
        "loudness_db": null,
        "track": {
            "id": "en.0",
            "lang": "en-US",
            "lang_name": "English",
            "is_default": true,
            "track_type": "original"
        },
        "drm_track_type": null,
        "drm_systems": []
    });
    serde_json::from_value(json).expect("valid audio stream JSON")
}

fn frameset() -> Frameset {
    let json = serde_json::json!({
        "url_template": "https://example.com/preview/$M.jpg",
        "frame_width": 160,
        "frame_height": 90,
        "page_count": 3,
        "total_count": 48,
        "duration_per_frame": 2500,
        "frames_per_page_x": 8,
        "frames_per_page_y": 2
    });
    serde_json::from_value(json).expect("valid frameset JSON")
}

#[test]
fn maps_video_stream() {
    let stream = piped_streams::piped_stream_from_video(&video_stream(), true);
    assert_eq!(stream.url.as_deref(), Some("https://example.com/video.mp4"));
    assert_eq!(stream.format.as_deref(), Some("MPEG_4"));
    assert_eq!(stream.quality.as_deref(), Some("1080p"));
    assert_eq!(stream.mime_type.as_deref(), Some("video/mp4"));
    assert_eq!(stream.codec.as_deref(), Some("avc1.640028"));
    assert!(stream.video_only);
    assert_eq!(stream.itag, 137);
    assert_eq!(stream.bitrate, 4_000_000);
    assert_eq!((stream.init_start, stream.init_end), (0, 523));
    assert_eq!((stream.index_start, stream.index_end), (524, 12_000));
    assert_eq!((stream.width, stream.height, stream.fps), (1920, 1080, 30));
    assert_eq!(stream.content_length, 50_000_000);
    assert_eq!(stream.audio_track_id, None);
}

/// fix-dub-track: a web-client track has no type or language of its own;
/// the protobuf `xtags` supply them, and a track rustypipe did type keeps
/// its own.
#[test]
fn a_web_track_takes_its_type_from_the_xtags() {
    let mut json = serde_json::to_value(audio_stream()).expect("serializes");
    json["track"]["track_type"] = serde_json::Value::Null;
    json["track"]["lang"] = serde_json::Value::Null;
    json["xtags"] = serde_json::json!("ChQKBWFjb250EgtkdWJiZWQtYXV0bwoKCgRsYW5nEgJ0YQ");
    let dub: AudioStream = serde_json::from_value(json).expect("valid audio stream JSON");
    let stream = piped_streams::piped_stream_from_audio(&dub);
    assert_eq!(stream.audio_track_type.as_deref(), Some("DUBBED"));
    assert_eq!(stream.audio_track_locale.as_deref(), Some("ta"));

    let mut json = serde_json::to_value(audio_stream()).expect("serializes");
    json["xtags"] = serde_json::json!("ChQKBWFjb250EgtkdWJiZWQtYXV0bwoKCgRsYW5nEgJ0YQ");
    let typed: AudioStream = serde_json::from_value(json).expect("valid audio stream JSON");
    let stream = piped_streams::piped_stream_from_audio(&typed);
    assert_eq!(
        stream.audio_track_type.as_deref(),
        Some("ORIGINAL"),
        "rustypipe's own type wins"
    );
    assert_eq!(stream.audio_track_locale.as_deref(), Some("en-US"));

    let mut json = serde_json::to_value(audio_stream()).expect("serializes");
    json["track"] = serde_json::Value::Null;
    json["xtags"] = serde_json::json!("ChEKBWFjb250EghvcmlnaW5hbAoNCgRsYW5nEgVlbi1VUw");
    let single: AudioStream = serde_json::from_value(json).expect("valid audio stream JSON");
    let stream = piped_streams::piped_stream_from_audio(&single);
    assert_eq!(
        stream.audio_track_type, None,
        "no track, no type (the Piped shape)"
    );
}

#[test]
fn maps_audio_stream() {
    let stream = piped_streams::piped_stream_from_audio(&audio_stream());
    assert_eq!(stream.url.as_deref(), Some("https://example.com/audio.m4a"));
    assert_eq!(stream.format.as_deref(), Some("M4A"));
    assert_eq!(stream.quality.as_deref(), Some("128 kbps"));
    assert_eq!(stream.mime_type.as_deref(), Some("audio/mp4"));
    assert_eq!(stream.codec.as_deref(), Some("mp4a.40.2"));
    assert!(!stream.video_only);
    assert_eq!(stream.itag, 140);
    assert_eq!(stream.bitrate, 130_000);
    assert_eq!((stream.init_start, stream.init_end), (0, 704));
    assert_eq!((stream.index_start, stream.index_end), (-1, -1));
    assert_eq!((stream.width, stream.height, stream.fps), (0, 0, 0));
    assert_eq!(stream.content_length, 1_600_000);
    assert_eq!(stream.audio_track_id.as_deref(), Some("en.0"));
    assert_eq!(stream.audio_track_name.as_deref(), Some("English"));
    assert_eq!(stream.audio_track_type.as_deref(), Some("ORIGINAL"));
    assert_eq!(stream.audio_track_locale.as_deref(), Some("en-US"));
}

#[test]
fn splits_mime() {
    assert_eq!(
        format::split_mime("video/mp4; codecs=\"avc1.640028\""),
        ("video/mp4".to_owned(), Some("avc1.640028".to_owned()))
    );
    assert_eq!(
        format::split_mime("audio/webm; codecs=\"opus\""),
        ("audio/webm".to_owned(), Some("opus".to_owned()))
    );
    assert_eq!(
        format::split_mime("video/mp4"),
        ("video/mp4".to_owned(), None)
    );
}

#[test]
fn format_names_are_piped_compatible() {
    let allowed = ["MPEG_4", "v3GPP", "WEBM", "M4A", "WEBMA", "WEBMA_OPUS"];
    let video = piped_streams::piped_stream_from_video(&video_stream(), true);
    let audio = piped_streams::piped_stream_from_audio(&audio_stream());
    let video_format = video.format.as_deref().unwrap_or("");
    let audio_format = audio.format.as_deref().unwrap_or("");
    assert!(
        allowed.contains(&video_format),
        "video format {video_format}"
    );
    assert!(
        allowed.contains(&audio_format),
        "audio format {audio_format}"
    );
}

#[test]
fn maps_subtitle() {
    let json = serde_json::json!({
        "url": "https://example.com/subs.vtt",
        "lang": "en",
        "lang_name": "English",
        "auto_generated": true
    });
    let subtitle: RustySubtitle = serde_json::from_value(json).expect("valid subtitle JSON");
    let subtitle = piped_streams::subtitle_from(&subtitle);
    assert_eq!(
        subtitle.url.as_deref(),
        Some("https://example.com/subs.vtt")
    );
    assert_eq!(subtitle.mime_type.as_deref(), Some("text/vtt"));
    assert_eq!(subtitle.name.as_deref(), Some("English"));
    assert_eq!(subtitle.code.as_deref(), Some("en"));
    assert!(subtitle.auto_generated);
}

/// YouTube caption URLs ask for WebVTT (any `fmt` replaced); other URLs
/// are kept as they are.
#[test]
fn caption_urls_ask_for_webvtt() {
    assert_eq!(
        piped_streams::webvtt_url("https://www.youtube.com/api/timedtext?v=abc&lang=en"),
        "https://www.youtube.com/api/timedtext?v=abc&lang=en&fmt=vtt"
    );
    assert_eq!(
        piped_streams::webvtt_url("https://www.youtube.com/api/timedtext?v=abc&fmt=srv3&lang=en"),
        "https://www.youtube.com/api/timedtext?v=abc&lang=en&fmt=vtt"
    );
    assert_eq!(
        piped_streams::webvtt_url("https://example.com/subs.vtt"),
        "https://example.com/subs.vtt"
    );
}

#[test]
fn maps_preview_frames() {
    let frames = piped_streams::preview_frames_from(&frameset());
    assert_eq!(
        frames.urls,
        vec![
            Some("https://example.com/preview/0.jpg".to_owned()),
            Some("https://example.com/preview/1.jpg".to_owned()),
            Some("https://example.com/preview/2.jpg".to_owned())
        ]
    );
    assert_eq!((frames.frame_width, frames.frame_height), (160, 90));
    assert_eq!(frames.total_count, 48);
    assert_eq!(frames.duration_per_frame, 2500);
    assert_eq!((frames.frames_per_page_x, frames.frames_per_page_y), (8, 2));
}

#[test]
fn picks_widest_thumbnail() {
    let json = serde_json::json!([
        { "url": "https://example.com/small.jpg", "width": 120, "height": 90 },
        { "url": "https://example.com/large.jpg", "width": 640, "height": 480 }
    ]);
    let thumbnails: Vec<Thumbnail> = serde_json::from_value(json).expect("valid thumbnail JSON");
    assert_eq!(
        best_thumbnail(&thumbnails).as_deref(),
        Some("https://example.com/large.jpg")
    );
    assert_eq!(best_thumbnail(&[]), None);
}

#[test]
fn maps_streams_from_player() {
    let json = serde_json::json!({
        "details": {
            "id": "dQw4w9WgXcQ",
            "name": "A Title",
            "description": "A description",
            "duration": 121,
            "thumbnail": [
                { "url": "https://example.com/t.jpg", "width": 120, "height": 90 }
            ],
            "channel_id": "UCx",
            "channel_name": "An Uploader",
            "view_count": 1_500_000_000,
            "keywords": ["rick", "roll"],
            "is_live": false,
            "is_live_content": false
        },
        "video_streams": [video_stream()],
        "video_only_streams": [],
        "audio_streams": [audio_stream()],
        "subtitles": [],
        "expires_in_seconds": 6_048_000,
        "valid_until": "2026-11-03T00:00:00Z",
        "hls_manifest_url": null,
        "dash_manifest_url": null,
        "preview_frames": [frameset()],
        "drm": null,
        "client_type": "ios",
        "visitor_data": null
    });
    let player: VideoPlayer = serde_json::from_value(json).expect("valid player JSON");
    let streams = streams_from_player(&player);
    assert_eq!(streams.title.as_deref(), Some("A Title"));
    assert_eq!(streams.description.as_deref(), Some("A description"));
    assert_eq!(streams.uploader.as_deref(), Some("An Uploader"));
    assert_eq!(streams.uploader_url.as_deref(), Some("/channel/UCx"));
    assert_eq!(
        streams.thumbnail_url.as_deref(),
        Some("https://example.com/t.jpg")
    );
    assert_eq!(
        streams.tags,
        vec![Some("rick".to_owned()), Some("roll".to_owned())]
    );
    assert_eq!(streams.duration, 121);
    assert_eq!(streams.views, 1_500_000_000);
    assert_eq!(streams.uploaded, -1);
    assert_eq!(streams.likes, -1);
    assert!(!streams.livestream);
    assert_eq!(streams.video_streams.len(), 1);
    assert!(!streams.video_streams[0].video_only);
    assert_eq!(streams.audio_streams.len(), 1);
    assert_eq!(streams.preview_frames.len(), 1);
}

#[test]
fn orders_video_only_streams_first() {
    let muxed = video_stream();
    let video_only = video_stream();
    let json = serde_json::json!({
        "details": {
            "id": "dQw4w9WgXcQ",
            "name": null,
            "description": null,
            "duration": 10,
            "thumbnail": [],
            "channel_id": "UCx",
            "channel_name": null,
            "view_count": null,
            "keywords": [],
            "is_live": false,
            "is_live_content": false
        },
        "video_streams": [muxed],
        "video_only_streams": [video_only],
        "audio_streams": [],
        "subtitles": [],
        "expires_in_seconds": 6_048_000,
        "valid_until": "2026-11-03T00:00:00Z",
        "hls_manifest_url": null,
        "dash_manifest_url": null,
        "preview_frames": [],
        "drm": null,
        "client_type": "ios",
        "visitor_data": null
    });
    let player: VideoPlayer = serde_json::from_value(json).expect("valid player JSON");
    let streams = streams_from_player(&player);
    assert_eq!(streams.video_streams.len(), 2);
    assert!(streams.video_streams[0].video_only);
    assert!(!streams.video_streams[1].video_only);
    assert_eq!(streams.views, -1);
}

#[test]
fn maps_video_item() {
    let json = serde_json::json!({
        "id": "abc123def45",
        "name": "Related Title",
        "duration": 42,
        "thumbnail": [
            { "url": "https://example.com/rel.jpg", "width": 120, "height": 90 }
        ],
        "channel": {
            "id": "UCy",
            "name": "A Channel",
            "avatar": [
                { "url": "https://example.com/av.jpg", "width": 80, "height": 80 }
            ],
            "verification": "verified",
            "subscriber_count": 1000
        },
        "publish_date": "2026-10-01T00:00:00Z",
        "publish_date_txt": "2 days ago",
        "view_count": 500,
        "is_live": false,
        "is_short": false,
        "is_upcoming": false,
        "short_description": "Some text"
    });
    let item: VideoItem = serde_json::from_value(json).expect("valid video item JSON");
    let item = stream_item_from_video_item(&item);
    assert_eq!(item.url.as_deref(), Some("/watch?v=abc123def45"));
    assert_eq!(item.r#type.as_deref(), Some("stream"));
    assert_eq!(item.title.as_deref(), Some("Related Title"));
    assert_eq!(
        item.thumbnail.as_deref(),
        Some("https://example.com/rel.jpg")
    );
    assert_eq!(item.uploader_name.as_deref(), Some("A Channel"));
    assert_eq!(item.uploader_url.as_deref(), Some("/channel/UCy"));
    assert_eq!(
        item.uploader_avatar.as_deref(),
        Some("https://example.com/av.jpg")
    );
    assert_eq!(item.uploaded_date.as_deref(), Some("2 days ago"));
    assert_eq!(item.short_description.as_deref(), Some("Some text"));
    assert_eq!(item.duration, 42);
    assert_eq!(item.views, 500);
    assert!(item.uploaded > 1_700_000_000_000, "uploaded is epoch ms");
    assert!(item.uploader_verified);
    assert!(!item.is_short);
    assert!(!item.is_live);
}

#[test]
fn maps_the_live_flag_of_a_video_item() {
    let json = serde_json::json!({
        "id": "abc123def45",
        "name": "A live stream",
        "duration": null,
        "thumbnail": [],
        "channel": null,
        "publish_date": null,
        "publish_date_txt": null,
        "view_count": null,
        "is_live": true,
        "is_short": false,
        "is_upcoming": false,
        "short_description": null
    });
    let item: VideoItem = serde_json::from_value(json).expect("valid video item JSON");
    let item = stream_item_from_video_item(&item);
    assert!(item.is_live);
    assert_eq!(item.duration, -1);
}

#[test]
fn maps_video_item_without_channel() {
    let json = serde_json::json!({
        "id": "abc123def45",
        "name": "Related Title",
        "duration": null,
        "thumbnail": [],
        "channel": null,
        "publish_date": null,
        "publish_date_txt": null,
        "view_count": null,
        "is_live": false,
        "is_short": true,
        "is_upcoming": false,
        "short_description": null
    });
    let item: VideoItem = serde_json::from_value(json).expect("valid video item JSON");
    let item = stream_item_from_video_item(&item);
    assert_eq!(item.url.as_deref(), Some("/watch?v=abc123def45"));
    assert_eq!(item.title.as_deref(), Some("Related Title"));
    assert_eq!(item.thumbnail, None);
    assert_eq!(item.uploader_name, None);
    assert_eq!(item.uploader_url, None);
    assert_eq!(item.uploader_avatar, None);
    assert_eq!(item.uploaded_date, None);
    assert_eq!(item.short_description, None);
    assert_eq!(item.duration, -1);
    assert_eq!(item.views, -1);
    assert_eq!(item.uploaded, -1);
    assert!(!item.uploader_verified);
    assert!(item.is_short);
}

#[test]
fn maps_chapter() {
    let json = serde_json::json!({
        "name": "Intro",
        "position": 10,
        "thumbnail": [
            { "url": "https://example.com/ch.jpg", "width": 120, "height": 90 }
        ]
    });
    let chapter: Chapter = serde_json::from_value(json).expect("valid chapter JSON");
    let chapter = items::chapter_from(&chapter);
    assert_eq!(chapter.title.as_deref(), Some("Intro"));
    assert_eq!(chapter.image.as_deref(), Some("https://example.com/ch.jpg"));
    assert_eq!(chapter.start, 10);
}

fn video_player(with_sabr: bool) -> VideoPlayer {
    let mut player = serde_json::json!({
        "details": {
            "id": "dQw4w9WgXcQ",
            "name": "A Title",
            "description": "A description",
            "duration": 121,
            "thumbnail": [
                { "url": "https://example.com/t.jpg", "width": 120, "height": 90 }
            ],
            "channel_id": "UCx",
            "channel_name": "An Uploader",
            "view_count": 1_500_000_000,
            "keywords": [],
            "is_live": false,
            "is_live_content": false
        },
        "video_streams": [{
            "url": "https://example.com/video.mp4",
            "itag": 137,
            "bitrate": 4_000_000,
            "average_bitrate": 3_900_000,
            "size": 50_000_000,
            "index_range": { "start": 524, "end": 12_000 },
            "init_range": { "start": 0, "end": 523 },
            "duration_ms": 121_052,
            "width": 1920,
            "height": 1080,
            "fps": 30,
            "quality": "1080p",
            "hdr": false,
            "mime": "video/mp4; codecs=\"avc1.640028\"",
            "format": "mp4",
            "codec": "avc1",
            "drm_track_type": null,
            "drm_systems": [],
            "last_modified": "1766961226342025",
            "xtags": null
        }],
        "video_only_streams": [],
        "audio_streams": [{
            "url": "https://example.com/audio.m4a",
            "itag": 140,
            "bitrate": 130_000,
            "average_bitrate": 128_000,
            "size": 1_600_000,
            "index_range": null,
            "init_range": { "start": 0, "end": 704 },
            "duration_ms": 121_052,
            "mime": "audio/mp4; codecs=\"mp4a.40.2\"",
            "format": "m4a",
            "codec": "mp4a",
            "channels": 2,
            "loudness_db": null,
            "track": {
                "id": "en.0",
                "lang": "en-US",
                "lang_name": "English",
                "is_default": true,
                "track_type": "original"
            },
            "drm_track_type": null,
            "drm_systems": [],
            "last_modified": "1766955925572207",
            "xtags": "lang:en-0"
        }],
        "subtitles": [],
        "expires_in_seconds": 6_048_000,
        "valid_until": "2026-11-03T00:00:00Z",
        "hls_manifest_url": null,
        "dash_manifest_url": null,
        "preview_frames": [frameset()],
        "drm": null,
        "client_type": "ios",
        "visitor_data": null
    });
    if with_sabr {
        let sabr = serde_json::json!({
            "server_abr_streaming_url":
                "https://sabr.example.invalid/videoplayback?sabr=SECRET",
            "video_playback_ustreamer_config": "REDACTED-videoPlaybackUstreamerConfig",
        });
        player
            .as_object_mut()
            .expect("player is an object")
            .extend(sabr.as_object().expect("sabr is an object").clone());
    }
    serde_json::from_value(player).expect("valid player JSON")
}

/// The SABR inputs and per-format metadata are copied onto [`Streams`] and
/// [`PipedStream`].
#[test]
fn maps_sabr_fields() {
    let streams = streams_from_player(&video_player(true));

    assert_eq!(
        streams.server_abr_streaming_url.as_deref(),
        Some("https://sabr.example.invalid/videoplayback?sabr=SECRET")
    );
    assert_eq!(
        streams.video_playback_ustreamer_config.as_deref(),
        Some("REDACTED-videoPlaybackUstreamerConfig")
    );
    assert_eq!(
        streams.video_streams[0].last_modified.as_deref(),
        Some("1766961226342025")
    );
    assert_eq!(streams.video_streams[0].xtags, None);
    assert_eq!(
        streams.audio_streams[0].last_modified.as_deref(),
        Some("1766955925572207")
    );
    assert_eq!(
        streams.audio_streams[0].xtags.as_deref(),
        Some("lang:en-0"),
        "xtags reach the model even though Piped only sees audioTrack*"
    );
}

/// Setting the SABR inputs must not change the serialized Piped JSON: the
/// fields are internal (serde(skip)) and must never leak to clients.
#[test]
fn sabr_fields_do_not_change_piped_json() {
    let without =
        serde_json::to_string(&streams_from_player(&video_player(false))).expect("serializes");
    let with =
        serde_json::to_string(&streams_from_player(&video_player(true))).expect("serializes");

    assert_eq!(without, with, "SABR fields leaked into the Piped JSON");
    for secret in [
        "serverAbrStreamingUrl",
        "videoPlaybackUstreamerConfig",
        "sabr.example.invalid",
        "REDACTED-videoPlaybackUstreamerConfig",
        "lastModified",
        "xtags",
    ] {
        assert!(
            !with.contains(secret),
            "leaked {secret} into the Piped JSON"
        );
    }
}
