//! GET /x/dash/{videoId}.mpd: a server-generated DASH manifest built from
//! the adaptive (video-only and audio-only) streams of the streams endpoint,
//! with every media URL pointing at the local proxy (phase 5d-2a).

use std::collections::BTreeMap;

use axum::body::Body;
use axum::extract::Path;
use axum::extract::State;
use axum::http::StatusCode;
use axum::http::header;
use axum::response::Response;

use extractor::Extractor;
use model::streams::PipedStream;
use model::streams::Streams;
use model::video_id::VideoId;

use crate::api_error::ApiError;
use crate::config::ApiState;
use crate::stream_urls::proxy_streams;

/// One representation collected from a usable adaptive stream.
#[derive(Clone)]
struct Representation {
    itag: i32,
    codecs: String,
    bandwidth: i64,
    width: Option<i32>,
    height: Option<i32>,
    frame_rate: Option<i32>,
    /// Audio track locale for `lang`, when known.
    lang: Option<String>,
    url: String,
    init_range: (i32, i32),
    index_range: (i32, i32),
}

/// The GET /x/dash/{videoId}.mpd handler: fetches the stream metadata through
/// the extractor (so every URL is already proxied) and returns a static
/// on-demand MPD. Live videos or videos without usable adaptive streams give
/// a 404; the client then falls back to the native player.
pub async fn dash_manifest<E>(
    State(state): State<ApiState<E>>,
    Path(video_id): Path<String>,
) -> Result<Response, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    // The route captures the whole file name, `videoId.mpd` (axum does not
    // allow a literal suffix after a path parameter).
    let id = video_id
        .strip_suffix(".mpd")
        .ok_or_else(|| ApiError::invalid_request("missing .mpd suffix"))?;
    let video_id =
        VideoId::try_new(id).map_err(|_| ApiError::invalid_request("invalid video ID"))?;
    let streams = state.extractor.streams(&video_id).await?;
    let streams = proxy_streams(
        streams,
        &state.public_url_proxy_base,
        state.hash_secret.as_deref(),
    );
    let xml =
        build_mpd(&streams).ok_or_else(|| ApiError::not_found("No DASH streams for this video"))?;
    Ok(dash_response(xml))
}

/// The 200 response of the handler.
fn dash_response(xml: String) -> Response {
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/dash+xml")
        .header(header::CACHE_CONTROL, "no-store")
        .body(Body::from(xml))
        .expect("static headers and a string body always build")
}

/// The static on-demand MPD for `streams`, or None when the video is live or
/// no adaptive stream has a usable URL and byte ranges.
pub(crate) fn build_mpd(streams: &Streams) -> Option<String> {
    if streams.livestream {
        return None;
    }
    let mut video: BTreeMap<(String, String), Vec<Representation>> = BTreeMap::new();
    let mut audio: BTreeMap<(String, String), Vec<Representation>> = BTreeMap::new();
    // Muxed entries (videoOnly = false) carry no separate audio; only the
    // video-only entries form the video representations.
    for stream in &streams.video_streams {
        if stream.video_only {
            add(&mut video, stream);
        }
    }
    for stream in &streams.audio_streams {
        add(&mut audio, stream);
    }
    if video.is_empty() && audio.is_empty() {
        return None;
    }
    let duration_attr = if streams.duration >= 0 {
        format!(" mediaPresentationDuration=\"PT{}S\"", streams.duration)
    } else {
        String::new()
    };
    let mut xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <MPD xmlns=\"urn:mpeg:dash:schema:mpd:2011\" \
         profiles=\"urn:mpeg:dash:profile:isoff-on-demand:2011\" \
         type=\"static\" minBufferTime=\"PT1.5S\"{duration_attr}>\n\
         <Period>\n"
    );
    for (sets, content_type) in [(&video, "video"), (&audio, "audio")] {
        for ((_mime, _family), reps) in sets {
            let mut reps = (*reps).clone();
            // Representations are ordered by ascending bandwidth; the sort is
            // stable, so itag order within equal bandwidth is preserved.
            reps.sort_by_key(|rep| rep.bandwidth);
            let lang = if content_type == "audio" {
                reps.iter().find_map(|rep| rep.lang.as_deref())
            } else {
                None
            };
            let lang_attr = lang
                .map(|lang| format!(" lang=\"{}\"", xml_escape(lang)))
                .unwrap_or_default();
            xml.push_str(&format!(
                "<AdaptationSet contentType=\"{content_type}\"{lang_attr}>\n"
            ));
            for rep in &reps {
                xml.push_str(&format!("{}\n", representation_xml(rep, content_type)));
            }
            xml.push_str("</AdaptationSet>\n");
        }
    }
    xml.push_str("</Period>\n</MPD>\n");
    Some(xml)
}

/// Adds `stream` to `sets` under its (MIME type, codec family) key, skipping
/// unusable streams and duplicate itags within the set.
fn add(sets: &mut BTreeMap<(String, String), Vec<Representation>>, stream: &PipedStream) {
    let Some((key, rep)) = representation(stream) else {
        return;
    };
    let entries = sets.entry(key).or_default();
    if !entries.iter().any(|entry| entry.itag == rep.itag) {
        entries.push(rep);
    }
}

/// The representation of `stream`, or None when the stream has no usable
/// URL, byte ranges, bitrate, MIME type or codec.
fn representation(stream: &PipedStream) -> Option<((String, String), Representation)> {
    // The URL is already proxied: a relative path under the proxy base or an
    // absolute URL with the server's public scheme (http or https). Anything
    // else (javascript:, data:, bare hostnames) is unusable and skipped.
    let url = stream.url.as_deref()?;
    if !url.starts_with('/') && !url.starts_with("http://") && !url.starts_with("https://") {
        return None;
    }
    if stream.bitrate <= 0 || stream.init_start > stream.init_end {
        return None;
    }
    if stream.index_start > stream.index_end {
        return None;
    }
    let codecs = stream.codec.clone()?;
    let mime = stream.mime_type.clone()?;
    let family = codec_family(&codecs).to_string();
    let lang = stream
        .audio_track_locale
        .as_deref()
        .filter(|locale| !locale.is_empty())
        .map(str::to_string);
    Some((
        (mime, family),
        Representation {
            itag: stream.itag,
            codecs,
            bandwidth: i64::from(stream.bitrate),
            width: (stream.width > 0).then_some(stream.width),
            height: (stream.height > 0).then_some(stream.height),
            frame_rate: (stream.fps > 0).then_some(stream.fps),
            lang,
            url: url.to_string(),
            init_range: (stream.init_start, stream.init_end),
            index_range: (stream.index_start, stream.index_end),
        },
    ))
}

/// The codec family of `codecs`: the part before the first dot (for example
/// "av01" of "av01.0.05M.08"), or the whole string when it has no dot.
fn codec_family(codecs: &str) -> &str {
    codecs.split('.').next().unwrap_or(codecs)
}

/// One `<Representation>` element, every dynamic value XML-escaped.
fn representation_xml(rep: &Representation, content_type: &str) -> String {
    let mut attrs = format!(
        " id=\"{}\" codecs=\"{}\" bandwidth=\"{}\"",
        rep.itag,
        xml_escape(&rep.codecs),
        rep.bandwidth
    );
    if let Some(width) = rep.width {
        attrs.push_str(&format!(" width=\"{width}\""));
    }
    if let Some(height) = rep.height {
        attrs.push_str(&format!(" height=\"{height}\""));
    }
    if let Some(frame_rate) = rep.frame_rate {
        attrs.push_str(&format!(" frameRate=\"{frame_rate}\""));
    }
    let mut xml = format!("<Representation{attrs}>");
    xml.push_str(&format!("<BaseURL>{}</BaseURL>", xml_escape(&rep.url)));
    xml.push_str(&format!(
        "<SegmentBase indexRange=\"{}-{}\"><Initialization range=\"{}-{}\"/></SegmentBase>",
        rep.index_range.0, rep.index_range.1, rep.init_range.0, rep.init_range.1
    ));
    if content_type == "audio" {
        // The model carries no channel count; DASH defaults to stereo.
        xml.push_str(
            "<AudioChannelConfiguration \
             schemeIdUri=\"urn:mpeg:dash:23003:3:audio_channel_configuration:2011\" \
             value=\"2\"/>",
        );
    }
    xml.push_str("</Representation>");
    xml
}

/// Escapes the five XML metacharacters in `value` for attributes and text.
pub(crate) fn xml_escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(c),
        }
    }
    out
}

#[cfg(test)]
#[path = "dash_manifest_tests.rs"]
mod tests;
