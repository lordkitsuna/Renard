//! The SABR DASH manifest (yt-sabr-3b): turns the formats and timeline a
//! live [`crate::sabr_serve`] stream describes into a static MPD whose
//! every URL is a signed `/proxy/sabr/...` segment URL. Clients never
//! learn that anything behind our segment routes speaks SABR.
//!
//! Manifest strategy (and its limits, given the 3a timeline): the session
//! knows each segment's exact duration as media headers arrive, but it
//! has only seen the head of the segment list when the manifest is
//! generated. We emit a `SegmentList` per Representation — one explicit,
//! individually signed `<SegmentURL>` per segment (a `$Number$` template
//! is impossible here: substituting the number would change the signed
//! path). The segments the stream has measured carry their real
//! sequences; the remaining duration is filled with continuation
//! segments of the last measured length. Limits: if the real segment
//! length or numbering diverges from that assumption later, the player's
//! clock estimate drifts (playback itself still works, because each URL
//! addresses its real sequence and the stream layer seeks on demand),
//! and a request past the real end answers 404, which players treat as
//! end-of-stream. Each `SegmentList` carries an `<Initialization
//! sourceURL>` child and a `<SegmentTimeline>` of the emitted durations
//! (a real DASH player needs both: the `initialization` attribute exists
//! only on `SegmentTemplate`, and a list without durations has no
//! timing — found by the first browser run, 2026-12-06). A Representation is capped at
//! [`SABR_MAX_MANIFEST_SEGMENTS`] URLs, so very long videos get a
//! manifest that ends early.

use std::collections::BTreeMap;

use sabr::FormatDescription;

use model::streams::PipedStream;
use model::streams::Streams;

use crate::dash_manifest::xml_escape;
use crate::sabr_proxy::{INIT_SEGMENT_URL, signed_sabr_url};

/// Per-Representation cap on emitted segment URLs (at the common 5 s
/// segment length this covers about two hours; longer videos get a
/// manifest that ends early — see the module docs).
pub const SABR_MAX_MANIFEST_SEGMENTS: usize = 1500;

/// How long the manifest handler waits for the stream to describe at
/// least one usable format before giving up (the session has to receive
/// one init segment and one media header first).
pub const SABR_MANIFEST_WAIT: std::time::Duration = std::time::Duration::from_secs(8);

/// Poll interval while waiting for the stream's first timeline entries.
pub const SABR_MANIFEST_POLL: std::time::Duration = std::time::Duration::from_millis(250);

/// Cap on one "drive" attempt inside [`SABR_MANIFEST_WAIT`]: a single
/// `get_segment`/`get_init` must never consume the whole manifest
/// budget, so the loop can keep polling every announced format.
pub const SABR_MANIFEST_DRIVE: std::time::Duration = std::time::Duration::from_secs(2);

/// One emitted segment: the stream's sequence number and our duration
/// assumption for it.
struct ManifestSegment {
    sequence: i64,
    duration_ms: i64,
}

/// One Representation ready to render: a stream format plus the player
/// metadata that names it (codec, size).
struct SabrRepresentation {
    itag: i32,
    last_modified: u64,
    codecs: String,
    bandwidth: i64,
    mime: String,
    width: Option<i32>,
    height: Option<i32>,
    frame_rate: Option<i32>,
    segments: Vec<ManifestSegment>,
}

/// The SABR MPD for one open stream, or `None` when no format of the
/// stream can carry a Representation (the handler then answers like for
/// a video without adaptive streams). `streams` supplies the plain
/// per-itag metadata (codecs, sizes, duration) from the player response;
/// `formats` comes from the live stream.
pub fn build_sabr_mpd(
    formats: &[FormatDescription],
    streams: &Streams,
    sid: &str,
    proxy_base: &str,
    hash_secret: Option<&str>,
    now_secs: u64,
) -> Option<String> {
    if streams.livestream || streams.duration < 0 {
        return None;
    }
    let total_ms = streams.duration.saturating_mul(1_000).max(0);
    let video_only_present = formats.iter().any(|format| {
        stream_metadata(streams, format).is_some_and(|meta| meta.width > 0 && meta.video_only)
    });
    let mut video: Vec<SabrRepresentation> = Vec::new();
    let mut audio: Vec<SabrRepresentation> = Vec::new();
    for format in formats {
        let Some(meta) = stream_metadata(streams, format) else {
            continue;
        };
        let is_audio = audio_side(format, meta);
        let is_video = !is_audio && meta.width > 0;
        // Muxed (video+audio in one) entries join the video set only
        // when the stream has no separate video-only formats at all.
        if is_video && !meta.video_only && video_only_present {
            continue;
        }
        if !is_audio && !is_video {
            continue;
        }
        let Some(representation) = representation(format, meta, total_ms) else {
            continue;
        };
        if is_audio {
            audio.push(representation);
        } else {
            video.push(representation);
        }
    }
    if video.is_empty() && audio.is_empty() {
        return None;
    }
    let duration_attr = format!(" mediaPresentationDuration=\"PT{}S\"", streams.duration);
    let mut xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <MPD xmlns=\"urn:mpeg:dash:schema:mpd:2011\" \
         profiles=\"urn:mpeg:dash:profile:isoff-on-demand:2011\" \
         type=\"static\" minBufferTime=\"PT1.5S\"{duration_attr}>\n\
         <Period>\n"
    );
    for (reps, content_type) in [(video, "video"), (audio, "audio")] {
        // One AdaptationSet per container (mime), like YouTube's own DASH:
        // a set's segments must all parse with the set's mimeType.
        let mut by_mime: BTreeMap<String, Vec<SabrRepresentation>> = BTreeMap::new();
        for representation in reps {
            by_mime
                .entry(representation.mime.clone())
                .or_default()
                .push(representation);
        }
        for (mime, mut set) in by_mime {
            set.sort_by_key(|representation| representation.bandwidth);
            xml.push_str(&format!(
                "<AdaptationSet contentType=\"{content_type}\" mimeType=\"{}\">\n",
                xml_escape(&mime)
            ));
            for representation in &set {
                xml.push_str(&representation_xml(
                    representation,
                    content_type,
                    sid,
                    proxy_base,
                    hash_secret,
                    now_secs,
                ));
                xml.push('\n');
            }
            xml.push_str("</AdaptationSet>\n");
        }
    }
    xml.push_str("</Period>\n</MPD>\n");
    Some(xml)
}

/// Below this height a SABR-only video ladder counts as a fallback case
/// when the plain links offer this much or more.
const LOW_QUALITY_HEIGHT: i32 = 360;

/// Why the formats a SABR session described so far make a worse manifest
/// than the plain links would, or `None` when they are good enough: a
/// side (audio, video) the video has but the session did not deliver
/// yet, or only a low-quality video ladder (YouTube starts low and a
/// slow or half-trusted session may stop there; seen 2026-12-22: 144p and
/// no audio where the plain links had 4K with audio).
#[must_use]
pub fn incomplete_reason(formats: &[FormatDescription], streams: &Streams) -> Option<String> {
    let total_ms = streams.duration.saturating_mul(1_000).max(0);
    let mut has_audio = false;
    let mut dubbed: Option<String> = None;
    let mut best_height: Option<i32> = None;
    for format in formats {
        let Some(meta) = stream_metadata(streams, format) else {
            continue;
        };
        if representation(format, meta, total_ms).is_none() {
            continue;
        }
        if audio_side(format, meta) {
            has_audio = true;
            if is_dub(meta) {
                dubbed = Some(meta.audio_track_name.clone().unwrap_or_default());
            }
        } else if meta.width > 0 {
            best_height = best_height.max(Some(meta.height));
        }
    }
    // fix-sabr-only: only formats with a link count as "what the plain
    // manifest offers" (URL-less ones are SABR-only).
    let plain_audio = streams.audio_streams.iter().any(PipedStream::has_url);
    let plain_height = streams
        .video_streams
        .iter()
        .filter(|stream| stream.width > 0 && stream.has_url())
        .map(|stream| stream.height)
        .max();
    if plain_audio && !has_audio {
        return Some("the session delivered no audio track in time".to_owned());
    }
    // A dub where the original exists: the plain manifest offers the
    // original (as the default) and every dub to choose from.
    let original_exists = streams.audio_streams.iter().any(|stream| !is_dub(stream));
    if let Some(name) = dubbed
        && original_exists
    {
        return Some(format!(
            "the session delivered a dubbed audio track ({name}) instead of the original"
        ));
    }
    match (plain_height, best_height) {
        (Some(_), None) => Some("the session delivered no video track in time".to_owned()),
        (Some(plain), Some(best)) if best < LOW_QUALITY_HEIGHT && plain >= LOW_QUALITY_HEIGHT => {
            Some(format!("the session delivered only {best}p video in time"))
        }
        _ => None,
    }
}

/// The player-response entry describing the same format the stream
/// selected: matched by itag and `lastModified` (dubbed audio tracks
/// share the itag and differ only there), else by itag alone; `None`
/// when the metadata is gone.
fn stream_metadata<'a>(
    streams: &'a Streams,
    format: &FormatDescription,
) -> Option<&'a PipedStream> {
    let all = || {
        streams
            .video_streams
            .iter()
            .chain(streams.audio_streams.iter())
            .filter(|stream| stream.itag == format.key.itag)
    };
    all()
        .find(|stream| {
            stream
                .last_modified
                .as_deref()
                .and_then(|value| value.parse::<u64>().ok())
                == Some(format.key.last_modified)
        })
        .or_else(|| all().next())
}

/// Whether a stream is a dubbed (not the original) audio track.
fn is_dub(stream: &PipedStream) -> bool {
    stream
        .audio_track_type
        .as_deref()
        .is_some_and(|kind| !kind.eq_ignore_ascii_case("original"))
}

/// Whether this format is the stream's audio-only side: an audio mime
/// when the stream named one, else the player metadata (no picture).
fn audio_side(format: &FormatDescription, meta: &PipedStream) -> bool {
    match format.mime_type.as_deref() {
        Some(mime) if mime.starts_with("audio/") => true,
        Some(mime) if mime.starts_with("video/") => false,
        _ => meta.width == 0 && meta.height == 0,
    }
}

/// The Representation for one stream format, or `None` when it has no
/// init segment (nothing to start from), no codec name, or no measured
/// segment to plan the timeline by.
fn representation(
    format: &FormatDescription,
    meta: &PipedStream,
    total_ms: i64,
) -> Option<SabrRepresentation> {
    if !format.has_init {
        return None;
    }
    let codecs = meta.codec.clone()?;
    let mime = format
        .mime_type
        .as_deref()
        .or(meta.mime_type.as_deref())
        .unwrap_or("application/octet-stream")
        .split(';')
        .next()?
        .trim()
        .to_string();
    // The player response's bitrate is the format's nominal rate; a pushed
    // media header's value is only a fallback (measured 2026-12-19: 36 kb/s
    // for a 360p VP9 format whose nominal rate is ~250 kb/s, which skews ABR).
    let bandwidth = if meta.bitrate > 0 {
        i64::from(meta.bitrate)
    } else {
        format.bitrate_bps.unwrap_or(0)
    };
    // The server often omits a segment's duration; the next segment's
    // start time then measures the current one. Entries whose duration
    // is neither given nor derivable (the unbounded last entry until a
    // successor arrives) are not yet usable for the plan.
    let mut segments: Vec<ManifestSegment> = Vec::new();
    for (index, entry) in format.timeline.iter().enumerate() {
        let measured = if entry.duration_ms > 0 {
            entry.duration_ms
        } else {
            format
                .timeline
                .get(index + 1)
                .map_or(0, |next| next.start_ms - entry.start_ms)
        };
        if measured > 0 {
            segments.push(ManifestSegment {
                sequence: entry.sequence,
                duration_ms: measured,
            });
        }
    }
    let last_duration = segments.last()?.duration_ms;
    let mut covered_ms: i64 = segments.iter().map(|segment| segment.duration_ms).sum();
    let mut next_sequence = segments.last().map_or(0, |segment| segment.sequence + 1);
    while covered_ms < total_ms && segments.len() < SABR_MAX_MANIFEST_SEGMENTS {
        covered_ms = covered_ms.saturating_add(last_duration);
        segments.push(ManifestSegment {
            sequence: next_sequence,
            duration_ms: last_duration,
        });
        next_sequence += 1;
    }
    segments.truncate(SABR_MAX_MANIFEST_SEGMENTS);
    if segments.is_empty() {
        return None;
    }
    Some(SabrRepresentation {
        itag: format.key.itag,
        last_modified: format.key.last_modified,
        codecs,
        bandwidth,
        mime,
        width: (meta.width > 0).then_some(meta.width),
        height: (meta.height > 0).then_some(meta.height),
        frame_rate: (meta.fps > 0).then_some(meta.fps),
        segments,
    })
}

/// The `<SegmentTimeline>` of `segments` (contiguous from 0; runs of one
/// duration folded into `r`).
fn segment_timeline(segments: &[ManifestSegment]) -> String {
    let mut xml = String::from("    <SegmentTimeline>\n");
    let mut index = 0;
    while index < segments.len() {
        let duration = segments[index].duration_ms;
        let run = segments[index..]
            .iter()
            .take_while(|segment| segment.duration_ms == duration)
            .count();
        let start = if index == 0 { " t=\"0\"" } else { "" };
        let repeat = if run > 1 {
            format!(" r=\"{}\"", run - 1)
        } else {
            String::new()
        };
        xml.push_str(&format!("      <S{start} d=\"{duration}\"{repeat}/>\n"));
        index += run;
    }
    xml.push_str("    </SegmentTimeline>\n");
    xml
}

/// One `<Representation>` with its signed init URL and one signed
/// `<SegmentURL>` per segment.
fn representation_xml(
    representation: &SabrRepresentation,
    content_type: &str,
    sid: &str,
    proxy_base: &str,
    hash_secret: Option<&str>,
    now_secs: u64,
) -> String {
    let mut attrs = format!(
        " id=\"{}\" codecs=\"{}\" bandwidth=\"{}\"",
        representation.itag,
        xml_escape(&representation.codecs),
        representation.bandwidth
    );
    if let Some(width) = representation.width {
        attrs.push_str(&format!(" width=\"{width}\""));
    }
    if let Some(height) = representation.height {
        attrs.push_str(&format!(" height=\"{height}\""));
    }
    if let Some(frame_rate) = representation.frame_rate {
        attrs.push_str(&format!(" frameRate=\"{frame_rate}\""));
    }
    let init_url = signed_sabr_url(
        proxy_base,
        sid,
        representation.itag,
        representation.last_modified,
        INIT_SEGMENT_URL,
        hash_secret,
        now_secs,
    );
    let mut xml = format!("<Representation{attrs}>\n");
    if content_type == "audio" {
        // The model carries no channel count; DASH defaults to stereo
        // (the same assumption the non-SABR manifest makes).
        xml.push_str(
            "  <AudioChannelConfiguration \
             schemeIdUri=\"urn:mpeg:dash:23003:3:audio_channel_configuration:2011\" \
             value=\"2\"/>\n",
        );
    }
    xml.push_str("  <SegmentList timescale=\"1000\">\n");
    xml.push_str(&format!(
        "    <Initialization sourceURL=\"{}\"/>\n",
        xml_escape(&init_url)
    ));
    xml.push_str(&segment_timeline(&representation.segments));
    for segment in &representation.segments {
        let url = signed_sabr_url(
            proxy_base,
            sid,
            representation.itag,
            representation.last_modified,
            &segment.sequence.to_string(),
            hash_secret,
            now_secs,
        );
        xml.push_str(&format!(
            "    <SegmentURL media=\"{}\"/>\n",
            xml_escape(&url)
        ));
    }
    xml.push_str("  </SegmentList>\n</Representation>");
    xml
}

#[cfg(test)]
#[path = "sabr_manifest_tests.rs"]
mod tests;
