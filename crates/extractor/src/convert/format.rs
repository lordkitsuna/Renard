use rustypipe::model::{AudioCodec, AudioFormat, AudioTrackType, VideoCodec, VideoFormat};
use std::ops::Range;

/// Splits a mimeType like `video/mp4; codecs="avc1.640028"` into the base
/// type (before the first `;`) and the `codecs="..."` parameter value, if
/// present.
pub(super) fn split_mime(mime: &str) -> (String, Option<String>) {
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

pub(super) fn range_start(range: Option<&Range<u32>>) -> i32 {
    range.map_or(-1, |r| r.start as i32)
}

pub(super) fn range_end(range: Option<&Range<u32>>) -> i32 {
    range.map_or(-1, |r| r.end as i32)
}

pub(super) fn video_format_name(format: VideoFormat) -> String {
    match format {
        VideoFormat::Webm => "WEBM".to_owned(),
        VideoFormat::ThreeGp => "v3GPP".to_owned(),
        _ => "MPEG_4".to_owned(),
    }
}

pub(super) fn audio_format_name(format: AudioFormat, codec: AudioCodec) -> String {
    match format {
        AudioFormat::Webm => match codec {
            AudioCodec::Opus => "WEBMA_OPUS".to_owned(),
            _ => "WEBMA".to_owned(),
        },
        _ => "M4A".to_owned(),
    }
}

pub(super) fn video_codec_name(codec: VideoCodec) -> String {
    match codec {
        VideoCodec::Avc1 => "avc1".to_owned(),
        VideoCodec::Vp9 => "vp9".to_owned(),
        VideoCodec::Av01 => "av01".to_owned(),
        VideoCodec::Mp4v => "mp4v".to_owned(),
        _ => "unknown".to_owned(),
    }
}

pub(super) fn audio_codec_name(codec: AudioCodec) -> String {
    match codec {
        AudioCodec::Mp4a => "mp4a".to_owned(),
        AudioCodec::Opus => "opus".to_owned(),
        AudioCodec::Ac3 => "ac3".to_owned(),
        AudioCodec::Ec3 => "ec3".to_owned(),
        _ => "unknown".to_owned(),
    }
}

pub(super) fn track_type_name(track_type: AudioTrackType) -> Option<String> {
    match track_type {
        AudioTrackType::Original => Some("ORIGINAL".to_owned()),
        AudioTrackType::Dubbed | AudioTrackType::DubbedAuto => Some("DUBBED".to_owned()),
        AudioTrackType::Descriptive => Some("DESCRIPTIVE".to_owned()),
        _ => None,
    }
}
