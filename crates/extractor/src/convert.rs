//! Conversion of rustypipe types into the Piped-Backend model types.
//!
//! Every function is pure: it only copies and rescales values, it never
//! touches the network. Fields that rustypipe cannot provide are left at
//! their "unknown" defaults (`-1`, `None`, empty).

use std::ops::Range;

use model::streams::{ChapterSegment, PipedStream, PreviewFrames, StreamItem, Streams, Subtitle};
use rustypipe::model::richtext::ToHtml;
use rustypipe::model::{
    AudioCodec, AudioFormat, AudioStream, AudioTrackType, Chapter, Frameset,
    Subtitle as RustySubtitle, Thumbnail, VideoCodec, VideoDetails, VideoFormat, VideoItem,
    VideoPlayer, VideoStream,
};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

/// Builds a [`Streams`] from a rustypipe [`VideoPlayer`].
pub fn streams_from_player(player: &VideoPlayer) -> Streams {
    let details = &player.details;

    let mut video_streams =
        Vec::with_capacity(player.video_only_streams.len() + player.video_streams.len());
    for stream in &player.video_only_streams {
        video_streams.push(piped_stream_from_video(stream, true));
    }
    for stream in &player.video_streams {
        video_streams.push(piped_stream_from_video(stream, false));
    }

    let mut audio_streams = Vec::with_capacity(player.audio_streams.len());
    for stream in &player.audio_streams {
        audio_streams.push(piped_stream_from_audio(stream));
    }

    let mut tags = Vec::with_capacity(details.keywords.len());
    for keyword in &details.keywords {
        tags.push(Some(keyword.clone()));
    }

    let mut subtitles = Vec::with_capacity(player.subtitles.len());
    for subtitle in &player.subtitles {
        subtitles.push(subtitle_from(subtitle));
    }

    let mut preview_frames = Vec::with_capacity(player.preview_frames.len());
    for frameset in &player.preview_frames {
        preview_frames.push(preview_frames_from(frameset));
    }

    Streams {
        title: details.name.clone(),
        description: details.description.clone(),
        upload_date: None,
        uploader: details.channel_name.clone(),
        uploader_url: Some(format!("/channel/{}", details.channel_id)),
        uploader_avatar: None,
        thumbnail_url: best_thumbnail(&details.thumbnail),
        hls: player.hls_manifest_url.clone(),
        dash: player.dash_manifest_url.clone(),
        lbry_id: None,
        category: None,
        license: None,
        visibility: None,
        tags,
        meta_info: Vec::new(),
        uploader_verified: false,
        duration: details.duration as i64,
        views: details.view_count.map_or(-1, |count| count as i64),
        likes: -1,
        dislikes: -1,
        uploader_subscriber_count: -1,
        uploaded: -1,
        audio_streams,
        video_streams,
        related_streams: Vec::new(),
        subtitles,
        livestream: details.is_live,
        proxy_url: None,
        chapters: Vec::new(),
        preview_frames,
        // rustypipe 0.11.4 does not expose SABR streaming; fill these when it
        // does (phase 5).
        server_abr_streaming_url: None,
        video_playback_ustreamer_config: None,
    }
}

/// Applies rustypipe [`VideoDetails`] onto the [`Streams`] built by
/// [`streams_from_player`]: description, dates, uploader info, related
/// streams and chapters.
///
/// Description links are kept as rustypipe produces them; rewriting them to
/// the proxy is a later step.
pub fn apply_details(streams: &mut Streams, details: &VideoDetails) {
    let channel = &details.channel;
    streams.description = Some(details.description.to_html());
    streams.likes = details.like_count.map_or(-1, |count| count as i64);
    streams.uploaded = details.publish_date.map_or(-1, date_to_millis);
    streams.upload_date = details
        .publish_date
        .and_then(|date| date.format(&Rfc3339).ok())
        .or_else(|| details.publish_date_txt.clone());
    streams.uploader_verified = channel.verification.verified();
    streams.uploader_subscriber_count = channel.subscriber_count.map_or(-1, |count| count as i64);
    streams.uploader_avatar = best_thumbnail(&channel.avatar);
    streams.uploader = Some(channel.name.clone());
    streams.uploader_url = Some(format!("/channel/{}", channel.id));
    let mut related = Vec::with_capacity(details.recommended.items.len());
    for item in &details.recommended.items {
        related.push(stream_item_from_video_item(item));
    }
    streams.related_streams = related;
    let mut chapters = Vec::with_capacity(details.chapters.len());
    for chapter in &details.chapters {
        chapters.push(chapter_from(chapter));
    }
    streams.chapters = chapters;
}

/// Builds a [`StreamItem`] from a rustypipe [`VideoItem`].
pub fn stream_item_from_video_item(item: &VideoItem) -> StreamItem {
    let channel = item.channel.as_ref();
    StreamItem {
        url: Some(format!("/watch?v={}", item.id)),
        r#type: Some("stream".to_owned()),
        title: Some(item.name.clone()),
        thumbnail: best_thumbnail(&item.thumbnail),
        uploader_name: channel.map(|c| c.name.clone()),
        uploader_url: channel.map(|c| format!("/channel/{}", c.id)),
        uploader_avatar: channel.and_then(|c| best_thumbnail(&c.avatar)),
        uploaded_date: item.publish_date_txt.clone(),
        short_description: item.short_description.clone(),
        duration: item.duration.map_or(-1, |seconds| seconds as i64),
        views: item.view_count.map_or(-1, |count| count as i64),
        uploaded: item.publish_date.map_or(-1, date_to_millis),
        uploader_verified: channel.is_some_and(|c| c.verification.verified()),
        is_short: item.is_short,
    }
}

/// Builds a [`ChapterSegment`] from a rustypipe [`Chapter`].
pub fn chapter_from(chapter: &Chapter) -> ChapterSegment {
    ChapterSegment {
        title: Some(chapter.name.clone()),
        image: best_thumbnail(&chapter.thumbnail),
        start: chapter.position as i32,
    }
}

/// Converts an [`OffsetDateTime`] into epoch milliseconds.
fn date_to_millis(date: OffsetDateTime) -> i64 {
    (date.unix_timestamp_nanos() / 1_000_000) as i64
}

/// Builds a [`PipedStream`] from a rustypipe [`VideoStream`].
pub fn piped_stream_from_video(stream: &VideoStream, video_only: bool) -> PipedStream {
    let (mime_type, codecs) = split_mime(&stream.mime);
    let codec = codecs.unwrap_or_else(|| video_codec_name(stream.codec));
    PipedStream {
        url: Some(stream.url.clone()),
        format: Some(video_format_name(stream.format)),
        quality: Some(stream.quality.clone()),
        mime_type: Some(mime_type),
        codec: Some(codec),
        audio_track_id: None,
        audio_track_name: None,
        audio_track_type: None,
        audio_track_locale: None,
        video_only,
        itag: stream.itag as i32,
        bitrate: stream.bitrate as i32,
        init_start: range_start(stream.init_range.as_ref()),
        init_end: range_end(stream.init_range.as_ref()),
        index_start: range_start(stream.index_range.as_ref()),
        index_end: range_end(stream.index_range.as_ref()),
        width: stream.width as i32,
        height: stream.height as i32,
        fps: stream.fps as i32,
        content_length: stream.size.map_or(-1, |size| size as i64),
    }
}

/// Builds a [`PipedStream`] from a rustypipe [`AudioStream`].
pub fn piped_stream_from_audio(stream: &AudioStream) -> PipedStream {
    let track = stream.track.as_ref();
    let (mime_type, codecs) = split_mime(&stream.mime);
    let codec = codecs.unwrap_or_else(|| audio_codec_name(stream.codec));
    PipedStream {
        url: Some(stream.url.clone()),
        format: Some(audio_format_name(stream.format, stream.codec)),
        quality: Some(format!("{} kbps", stream.average_bitrate / 1000)),
        mime_type: Some(mime_type),
        codec: Some(codec),
        audio_track_id: track.map(|t| t.id.clone()),
        audio_track_name: track.map(|t| t.lang_name.clone()),
        audio_track_type: track.and_then(|t| t.track_type).and_then(track_type_name),
        audio_track_locale: track.and_then(|t| t.lang.clone()),
        video_only: false,
        itag: stream.itag as i32,
        bitrate: stream.bitrate as i32,
        init_start: range_start(stream.init_range.as_ref()),
        init_end: range_end(stream.init_range.as_ref()),
        index_start: range_start(stream.index_range.as_ref()),
        index_end: range_end(stream.index_range.as_ref()),
        width: 0,
        height: 0,
        fps: 0,
        content_length: stream.size as i64,
    }
}

/// Builds a [`Subtitle`] from a rustypipe subtitle.
pub fn subtitle_from(subtitle: &RustySubtitle) -> Subtitle {
    Subtitle {
        url: Some(subtitle.url.clone()),
        mime_type: Some("text/vtt".to_owned()),
        name: Some(subtitle.lang_name.clone()),
        code: Some(subtitle.lang.clone()),
        auto_generated: subtitle.auto_generated,
    }
}

/// Builds a [`PreviewFrames`] from a rustypipe [`Frameset`].
pub fn preview_frames_from(frameset: &Frameset) -> PreviewFrames {
    let mut urls = Vec::with_capacity(frameset.page_count as usize);
    for url in frameset.urls() {
        urls.push(Some(url));
    }
    PreviewFrames {
        urls,
        frame_width: frameset.frame_width as i32,
        frame_height: frameset.frame_height as i32,
        total_count: frameset.total_count as i32,
        duration_per_frame: frameset.duration_per_frame as i32,
        frames_per_page_x: frameset.frames_per_page_x as i32,
        frames_per_page_y: frameset.frames_per_page_y as i32,
    }
}

/// Returns the URL of the thumbnail with the largest width, if any.
pub fn best_thumbnail(thumbnails: &[Thumbnail]) -> Option<String> {
    thumbnails
        .iter()
        .max_by_key(|thumbnail| thumbnail.width)
        .map(|thumbnail| thumbnail.url.clone())
}

/// Splits a mimeType like `video/mp4; codecs="avc1.640028"` into the base
/// type (before the first `;`) and the `codecs="..."` parameter value, if
/// present.
fn split_mime(mime: &str) -> (String, Option<String>) {
    let (base, parameters) = match mime.split_once(';') {
        Some((base, parameters)) => (base, parameters),
        None => (mime, ""),
    };
    let codecs = parameters.split(',').find_map(|parameter| {
        let value = parameter.trim().strip_prefix("codecs=\"")?;
        value.strip_suffix('"').map(str::to_owned)
    });
    (base.trim().to_owned(), codecs)
}

fn range_start(range: Option<&Range<u32>>) -> i32 {
    range.map_or(-1, |r| r.start as i32)
}

fn range_end(range: Option<&Range<u32>>) -> i32 {
    range.map_or(-1, |r| r.end as i32)
}

fn video_format_name(format: VideoFormat) -> String {
    match format {
        VideoFormat::Webm => "WEBM".to_owned(),
        VideoFormat::ThreeGp => "v3GPP".to_owned(),
        _ => "MPEG_4".to_owned(),
    }
}

fn audio_format_name(format: AudioFormat, codec: AudioCodec) -> String {
    match format {
        AudioFormat::Webm => match codec {
            AudioCodec::Opus => "WEBMA_OPUS".to_owned(),
            _ => "WEBMA".to_owned(),
        },
        _ => "M4A".to_owned(),
    }
}

fn video_codec_name(codec: VideoCodec) -> String {
    match codec {
        VideoCodec::Avc1 => "avc1".to_owned(),
        VideoCodec::Vp9 => "vp9".to_owned(),
        VideoCodec::Av01 => "av01".to_owned(),
        VideoCodec::Mp4v => "mp4v".to_owned(),
        _ => "unknown".to_owned(),
    }
}

fn audio_codec_name(codec: AudioCodec) -> String {
    match codec {
        AudioCodec::Mp4a => "mp4a".to_owned(),
        AudioCodec::Opus => "opus".to_owned(),
        AudioCodec::Ac3 => "ac3".to_owned(),
        AudioCodec::Ec3 => "ec3".to_owned(),
        _ => "unknown".to_owned(),
    }
}

fn track_type_name(track_type: AudioTrackType) -> Option<String> {
    match track_type {
        AudioTrackType::Original => Some("ORIGINAL".to_owned()),
        AudioTrackType::Dubbed | AudioTrackType::DubbedAuto => Some("DUBBED".to_owned()),
        AudioTrackType::Descriptive => Some("DESCRIPTIVE".to_owned()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let stream = piped_stream_from_video(&video_stream(), true);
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

    #[test]
    fn maps_audio_stream() {
        let stream = piped_stream_from_audio(&audio_stream());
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
            split_mime("video/mp4; codecs=\"avc1.640028\""),
            ("video/mp4".to_owned(), Some("avc1.640028".to_owned()))
        );
        assert_eq!(
            split_mime("audio/webm; codecs=\"opus\""),
            ("audio/webm".to_owned(), Some("opus".to_owned()))
        );
        assert_eq!(split_mime("video/mp4"), ("video/mp4".to_owned(), None));
    }

    #[test]
    fn format_names_are_piped_compatible() {
        let allowed = ["MPEG_4", "v3GPP", "WEBM", "M4A", "WEBMA", "WEBMA_OPUS"];
        let video = piped_stream_from_video(&video_stream(), true);
        let audio = piped_stream_from_audio(&audio_stream());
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
        let subtitle = subtitle_from(&subtitle);
        assert_eq!(
            subtitle.url.as_deref(),
            Some("https://example.com/subs.vtt")
        );
        assert_eq!(subtitle.mime_type.as_deref(), Some("text/vtt"));
        assert_eq!(subtitle.name.as_deref(), Some("English"));
        assert_eq!(subtitle.code.as_deref(), Some("en"));
        assert!(subtitle.auto_generated);
    }

    #[test]
    fn maps_preview_frames() {
        let frames = preview_frames_from(&frameset());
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
        let thumbnails: Vec<Thumbnail> =
            serde_json::from_value(json).expect("valid thumbnail JSON");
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
        let chapter = chapter_from(&chapter);
        assert_eq!(chapter.title.as_deref(), Some("Intro"));
        assert_eq!(chapter.image.as_deref(), Some("https://example.com/ch.jpg"));
        assert_eq!(chapter.start, 10);
    }
}
