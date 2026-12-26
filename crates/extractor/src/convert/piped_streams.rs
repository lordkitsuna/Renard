use model::streams::{PipedStream, PreviewFrames, Subtitle};
use rustypipe::model::{AudioStream, Frameset, Subtitle as RustySubtitle, Thumbnail, VideoStream};

use super::{format, xtags};

/// Builds a [`PipedStream`] from a rustypipe [`VideoStream`].
pub fn piped_stream_from_video(stream: &VideoStream, video_only: bool) -> PipedStream {
    let (mime_type, codecs) = format::split_mime(&stream.mime);
    let codec = codecs.unwrap_or_else(|| format::video_codec_name(stream.codec));
    PipedStream {
        url: Some(stream.url.clone()),
        format: Some(format::video_format_name(stream.format)),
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
        init_start: format::range_start(stream.init_range.as_ref()),
        init_end: format::range_end(stream.init_range.as_ref()),
        index_start: format::range_start(stream.index_range.as_ref()),
        index_end: format::range_end(stream.index_range.as_ref()),
        width: stream.width as i32,
        height: stream.height as i32,
        fps: stream.fps as i32,
        content_length: stream.size.map_or(-1, |size| size as i64),
        last_modified: stream.last_modified.clone(),
        xtags: stream.xtags.clone(),
    }
}

/// Builds a [`PipedStream`] from a rustypipe [`AudioStream`].
pub fn piped_stream_from_audio(stream: &AudioStream) -> PipedStream {
    let track = stream.track.as_ref();
    // fix-dub-track: the web clients' `xtags` are protobuf, which rustypipe
    // does not read; fill what it left empty from them.
    let tags = match (track, stream.xtags.as_deref()) {
        (Some(_), Some(xtags)) => xtags::xtags_track(xtags),
        _ => xtags::XtagsTrack::default(),
    };
    let (mime_type, codecs) = format::split_mime(&stream.mime);
    let codec = codecs.unwrap_or_else(|| format::audio_codec_name(stream.codec));
    PipedStream {
        url: Some(stream.url.clone()),
        format: Some(format::audio_format_name(stream.format, stream.codec)),
        quality: Some(format!("{} kbps", stream.average_bitrate / 1000)),
        mime_type: Some(mime_type),
        codec: Some(codec),
        audio_track_id: track.map(|t| t.id.clone()),
        audio_track_name: track.map(|t| t.lang_name.clone()),
        audio_track_type: track
            .and_then(|t| t.track_type)
            .or(tags.track_type)
            .and_then(format::track_type_name),
        audio_track_locale: track.and_then(|t| t.lang.clone()).or(tags.lang),
        video_only: false,
        itag: stream.itag as i32,
        bitrate: stream.bitrate as i32,
        init_start: format::range_start(stream.init_range.as_ref()),
        init_end: format::range_end(stream.init_range.as_ref()),
        index_start: format::range_start(stream.index_range.as_ref()),
        index_end: format::range_end(stream.index_range.as_ref()),
        width: 0,
        height: 0,
        fps: 0,
        content_length: stream.size as i64,
        last_modified: stream.last_modified.clone(),
        xtags: stream.xtags.clone(),
    }
}

/// Builds a [`Subtitle`] from a rustypipe subtitle.
pub fn subtitle_from(subtitle: &RustySubtitle) -> Subtitle {
    Subtitle {
        url: Some(webvtt_url(&subtitle.url)),
        mime_type: Some("text/vtt".to_owned()),
        name: Some(subtitle.lang_name.clone()),
        code: Some(subtitle.lang.clone()),
        auto_generated: subtitle.auto_generated,
    }
}

/// A YouTube caption URL (`…/api/timedtext?…`) asking for WebVTT, the
/// format the subtitle's `mimeType` promises: without `fmt` YouTube answers
/// another format, or a 400 (live check 12-09). Any other URL is kept.
pub fn webvtt_url(url: &str) -> String {
    let (path, query) = url.split_once('?').unwrap_or((url, ""));
    if !path.ends_with("/api/timedtext") {
        return url.to_owned();
    }
    let mut pairs: Vec<&str> = query
        .split('&')
        .filter(|pair| !pair.is_empty() && !pair.starts_with("fmt="))
        .collect();
    pairs.push("fmt=vtt");
    format!("{path}?{}", pairs.join("&"))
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
