//! Unit tests for the SABR MPD builder: the golden document shape,
//! signed per-segment URLs, duration handling, format classification
//! and the manifest size cap.

use bytes::Bytes;

use model::streams::{PipedStream, Streams};
use sabr::{FormatDescription, FormatKey, TimelineEntry};

use super::*;
use crate::dash_manifest::xml_escape;
use crate::sabr_proxy::{signed_sabr_url, verify_signed};

const SID: &str = "testsidtestsid";
const SECRET: &str = "manifest-unit-secret";
const PROXY_BASE: &str = "https://example.com/proxy";
const NOW: u64 = 1_700_000_000;

/// A ten-second VOD with one video-only, one audio-only and one muxed
/// stream (the muxed one carries a SABR URL too, and must never appear).
/// A player answer whose formats all have plain links (fix-sabr-only:
/// a format without a URL is SABR-only and offers nothing plain).
fn streams() -> Streams {
    Streams {
        title: Some("SABR Test".to_string()),
        duration: 10,
        video_streams: vec![
            PipedStream {
                mime_type: Some("video/mp4".into()),
                codec: Some("av01.0.08M.08".into()),
                video_only: true,
                url: Some("https://www.youtube.com/videoplayback?itag=137".into()),
                itag: 137,
                bitrate: 4_000_000,
                width: 1_280,
                height: 720,
                fps: 30,
                ..Default::default()
            },
            PipedStream {
                mime_type: Some("video/mp4".into()),
                codec: Some("avc1.4d401e".into()),
                video_only: false,
                url: Some("https://www.youtube.com/videoplayback?itag=18".into()),
                itag: 18,
                bitrate: 500_000,
                width: 640,
                height: 360,
                fps: 30,
                ..Default::default()
            },
        ],
        audio_streams: vec![PipedStream {
            mime_type: Some("audio/mp4".into()),
            codec: Some("mp4a.40.2".into()),
            video_only: false,
            url: Some("https://www.youtube.com/videoplayback?itag=140".into()),
            itag: 140,
            bitrate: 128_000,
            ..Default::default()
        }],
        ..Streams::default()
    }
}

/// One stream-side format with a measured timeline.
fn format(
    itag: i32,
    last_modified: u64,
    mime: &str,
    bitrate: i64,
    durations: &[i64],
) -> FormatDescription {
    FormatDescription {
        key: FormatKey {
            itag,
            last_modified,
        },
        xtags: String::new(),
        mime_type: Some(mime.to_string()),
        bitrate_bps: Some(bitrate),
        has_init: true,
        init_segment: Some(Bytes::from_static(b"INIT")),
        timeline: durations
            .iter()
            .enumerate()
            .scan(0i64, |start_ms, (index, duration)| {
                let entry = TimelineEntry {
                    sequence: index as i64,
                    start_ms: *start_ms,
                    duration_ms: *duration,
                    byte_len: None,
                };
                *start_ms += duration;
                Some(entry)
            })
            .collect(),
    }
}

fn formats() -> Vec<FormatDescription> {
    vec![
        format(137, 1_700, "video/mp4", 4_000_000, &[5_000, 5_000]),
        format(18, 1_800, "video/mp4", 500_000, &[5_000, 5_000]),
        format(140, 1_600, "audio/mp4", 128_000, &[6_000, 4_000]),
    ]
}

#[test]
fn golden_manifest_shape() {
    let xml = build_sabr_mpd(&formats(), &streams(), SID, PROXY_BASE, Some(SECRET), NOW)
        .expect("the streams carry a video and an audio representation");
    let init_video = signed_sabr_url(
        PROXY_BASE,
        SID,
        137,
        1_700,
        INIT_SEGMENT_URL,
        Some(SECRET),
        NOW,
    );
    let init_audio = signed_sabr_url(
        PROXY_BASE,
        SID,
        140,
        1_600,
        INIT_SEGMENT_URL,
        Some(SECRET),
        NOW,
    );
    let seg = |itag: i32, lm: u64, n: i64| {
        signed_sabr_url(PROXY_BASE, SID, itag, lm, &n.to_string(), Some(SECRET), NOW)
    };
    let expected = [
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>",
        "<MPD xmlns=\"urn:mpeg:dash:schema:mpd:2011\" \
         profiles=\"urn:mpeg:dash:profile:isoff-on-demand:2011\" \
         type=\"static\" minBufferTime=\"PT1.5S\" mediaPresentationDuration=\"PT10S\">",
        "<Period>",
        "<AdaptationSet contentType=\"video\" mimeType=\"video/mp4\">",
        "<Representation id=\"137\" codecs=\"av01.0.08M.08\" bandwidth=\"4000000\" \
         width=\"1280\" height=\"720\" frameRate=\"30\">",
        "  <SegmentList timescale=\"1000\">",
        &format!(
            "    <Initialization sourceURL=\"{}\"/>",
            xml_escape(&init_video)
        ),
        "    <SegmentTimeline>",
        "      <S t=\"0\" d=\"5000\" r=\"1\"/>",
        "    </SegmentTimeline>",
        &format!(
            "    <SegmentURL media=\"{}\"/>",
            xml_escape(&seg(137, 1_700, 0))
        ),
        &format!(
            "    <SegmentURL media=\"{}\"/>",
            xml_escape(&seg(137, 1_700, 1))
        ),
        "  </SegmentList>",
        "</Representation>",
        "</AdaptationSet>",
        "<AdaptationSet contentType=\"audio\" mimeType=\"audio/mp4\">",
        "<Representation id=\"140\" codecs=\"mp4a.40.2\" bandwidth=\"128000\">",
        "  <AudioChannelConfiguration \
         schemeIdUri=\"urn:mpeg:dash:23003:3:audio_channel_configuration:2011\" \
         value=\"2\"/>",
        "  <SegmentList timescale=\"1000\">",
        &format!(
            "    <Initialization sourceURL=\"{}\"/>",
            xml_escape(&init_audio)
        ),
        "    <SegmentTimeline>",
        "      <S t=\"0\" d=\"6000\"/>",
        "      <S d=\"4000\"/>",
        "    </SegmentTimeline>",
        &format!(
            "    <SegmentURL media=\"{}\"/>",
            xml_escape(&seg(140, 1_600, 0))
        ),
        &format!(
            "    <SegmentURL media=\"{}\"/>",
            xml_escape(&seg(140, 1_600, 1))
        ),
        "  </SegmentList>",
        "</Representation>",
        "</AdaptationSet>",
        "</Period>",
        "</MPD>",
    ]
    .join("\n")
        + "\n";
    assert_eq!(xml, expected);
    assert!(
        !xml.contains(SECRET),
        "the hash secret never enters the MPD"
    );
    assert!(
        !xml.contains("ustreamer"),
        "no session detail enters the MPD"
    );
    assert!(
        !xml.contains("itag=18") && !xml.contains("_1800"),
        "the muxed format is skipped while video-only formats exist"
    );
}

#[test]
fn every_segment_url_verifies() {
    let xml = build_sabr_mpd(&formats(), &streams(), SID, PROXY_BASE, Some(SECRET), NOW)
        .expect("a manifest");
    let mut urls = 0;
    for line in xml.lines() {
        let Some(rest) = line.trim().strip_prefix("<SegmentURL media=\"") else {
            continue;
        };
        let url = rest.trim_end_matches("\"/>").replace("&amp;", "&");
        let (href, query) = url.split_once('?').expect("a signed URL");
        // The handler verifies against the request path, not the URL.
        let path = &href[href.find("/proxy").expect("the URL is under /proxy")..];
        let pairs: Vec<(String, String)> = url::form_urlencoded::parse(query.as_bytes())
            .map(|(key, value)| (key.into_owned(), value.into_owned()))
            .collect();
        assert!(
            verify_signed(path, &pairs, Some(SECRET), NOW).is_ok(),
            "every URL in the manifest is a valid signed link: {url}"
        );
        urls += 1;
    }
    assert_eq!(urls, 4, "the golden manifest carries four segment URLs");
}

#[test]
fn segment_lists_use_standard_dash_children() {
    // A browser run (2026-12-06): Shaka rejected `SegmentList@initialization`
    // (a SegmentTemplate-only attribute) and a list without timing.
    let xml =
        build_sabr_mpd(&formats(), &streams(), SID, PROXY_BASE, None, NOW).expect("a manifest");
    assert!(
        !xml.contains("initialization="),
        "no template-only attribute"
    );
    assert!(
        !xml.contains(" duration="),
        "timing comes from the timeline"
    );
    assert_eq!(xml.matches("<Initialization sourceURL=").count(), 2);
    assert_eq!(xml.matches("<SegmentTimeline>").count(), 2);
    // DASH order inside a SegmentList: Initialization, SegmentTimeline,
    // then the SegmentURLs.
    for list in xml.split("<SegmentList").skip(1) {
        let init = list.find("<Initialization").expect("an init");
        let timeline = list.find("<SegmentTimeline>").expect("a timeline");
        let first_url = list.find("<SegmentURL").expect("segments");
        assert!(init < timeline && timeline < first_url, "{list}");
    }
}

/// The timeline [`push_segment_timeline`] writes, on its own.
fn segment_timeline(segments: &[ManifestSegment]) -> String {
    let mut xml = String::new();
    push_segment_timeline(&mut xml, segments);
    xml
}

#[test]
fn the_timeline_folds_runs_and_counts_every_segment() {
    let segments: Vec<ManifestSegment> = [4000, 4000, 4000, 2000, 4000]
        .iter()
        .enumerate()
        .map(|(index, &duration_ms)| ManifestSegment {
            sequence: i64::try_from(index).expect("small"),
            duration_ms,
        })
        .collect();
    assert_eq!(
        segment_timeline(&segments),
        "    <SegmentTimeline>\n      <S t=\"0\" d=\"4000\" r=\"2\"/>\n      \
         <S d=\"2000\"/>\n      <S d=\"4000\"/>\n    </SegmentTimeline>\n"
    );
}

#[test]
fn measured_head_is_extended_to_the_video_length() {
    // One measured 5 s segment for a 20 s video: the manifest extends to
    // four 5 s segments with continuing sequence numbers.
    let formats = vec![format(137, 1_700, "video/mp4", 4_000_000, &[5_000])];
    let long = Streams {
        duration: 20,
        ..streams()
    };
    let xml = build_sabr_mpd(&formats, &long, SID, PROXY_BASE, None, NOW).expect("a manifest");
    assert_eq!(xml.matches("<SegmentURL").count(), 4, "20 s / 5 s");
    assert!(
        xml.contains(&format!("/proxy/sabr/{SID}/137_1700/3?")),
        "the continuation keeps counting sequences"
    );
}

#[test]
fn manifest_is_capped() {
    let long = Streams {
        duration: 100_000,
        ..streams()
    };
    let xml = build_sabr_mpd(&formats(), &long, SID, PROXY_BASE, None, NOW).expect("a manifest");
    for set in xml.split("<Representation").skip(1) {
        let urls = set.matches("<SegmentURL").count();
        assert!(
            urls <= SABR_MAX_MANIFEST_SEGMENTS,
            "one representation holds {urls} URLs at most"
        );
    }
    assert!(
        xml.matches("<SegmentURL").count() > SABR_MAX_MANIFEST_SEGMENTS,
        "the cap binds per representation, not for the whole document"
    );
}

#[test]
fn unusable_inputs_have_no_manifest() {
    let live = Streams {
        livestream: true,
        ..streams()
    };
    assert!(
        build_sabr_mpd(&formats(), &live, SID, PROXY_BASE, None, NOW).is_none(),
        "live streams keep the native player"
    );
    let no_length = Streams {
        duration: -1,
        ..streams()
    };
    assert!(
        build_sabr_mpd(&formats(), &no_length, SID, PROXY_BASE, None, NOW).is_none(),
        "an unknown length cannot be planned"
    );
    let without_init = formats()
        .into_iter()
        .map(|mut description| {
            description.has_init = false;
            description
        })
        .collect::<Vec<_>>();
    assert!(
        build_sabr_mpd(&without_init, &streams(), SID, PROXY_BASE, None, NOW).is_none(),
        "a format without an init segment cannot start a representation"
    );
    let empty_timeline = formats()
        .into_iter()
        .map(|mut description| {
            description.timeline.clear();
            description
        })
        .collect::<Vec<_>>();
    assert!(
        build_sabr_mpd(&empty_timeline, &streams(), SID, PROXY_BASE, None, NOW).is_none(),
        "no measured segment means nothing to plan by"
    );
}

/// One format whose media headers carry no durations (duration_ms 0):
/// durations must be measured as the start-time delta to the next
/// entry; an entry with neither (the unbounded last one) is not usable.
fn unmeasured_format(
    itag: i32,
    last_modified: u64,
    mime: &str,
    bitrate: i64,
    starts: &[i64],
    durations: &[i64],
) -> FormatDescription {
    FormatDescription {
        key: FormatKey {
            itag,
            last_modified,
        },
        xtags: String::new(),
        mime_type: Some(mime.to_string()),
        bitrate_bps: Some(bitrate),
        has_init: true,
        init_segment: Some(Bytes::from_static(b"INIT")),
        timeline: starts
            .iter()
            .zip(durations)
            .enumerate()
            .map(|(index, (start_ms, duration_ms))| TimelineEntry {
                sequence: index as i64,
                start_ms: *start_ms,
                duration_ms: *duration_ms,
                byte_len: None,
            })
            .collect(),
    }
}

#[test]
fn durations_come_from_start_deltas_when_headers_omit_them() {
    let video = unmeasured_format(
        137,
        1_700,
        "video/mp4",
        4_000_000,
        &[0, 5_000, 10_000],
        &[0, 0, 0],
    );
    let audio = unmeasured_format(140, 1_600, "audio/mp4", 128_000, &[0, 3_000], &[0, 4_000]);
    let xml = build_sabr_mpd(
        &[video, audio],
        &streams(),
        SID,
        PROXY_BASE,
        Some(SECRET),
        NOW,
    )
    .expect("a manifest");
    let has = |itag: i32, last_modified: u64, sequence: i64| {
        let url = signed_sabr_url(
            PROXY_BASE,
            SID,
            itag,
            last_modified,
            &sequence.to_string(),
            Some(SECRET),
            NOW,
        );
        // The MPD carries the URL XML-escaped (`&` becomes `&amp;`).
        xml.contains(&url.replace('&', "&amp;"))
    };
    // Video: 0 and 5000 measured by delta (total 10 s, no tail), the
    // unbounded third entry is not advertised.
    assert!(
        has(137, 1_700, 0) && has(137, 1_700, 1),
        "delta-measured video segments"
    );
    assert!(!has(137, 1_700, 2), "the unmeasured tail is not advertised");
    // Audio: 3000 by delta + 4000 given, then one extrapolated segment
    // to cover the 10 s total.
    assert!(
        has(140, 1_600, 0) && has(140, 1_600, 1),
        "audio head segments"
    );
    assert!(has(140, 1_600, 2), "the extrapolated tail segment");
}

/// A full ladder mixes containers: each mime gets its own AdaptationSet
/// (a set's segments must parse with its mimeType; one `video/webm` set
/// holding MP4 AV1 stalled playback, 2026-12-19), and the bandwidth is
/// the player response's nominal bitrate, not a pushed header's value.
#[test]
fn each_container_gets_its_own_adaptation_set_and_nominal_bandwidth() {
    let mut streams = streams();
    streams.video_streams.push(PipedStream {
        mime_type: Some("video/webm".into()),
        codec: Some("vp09.00.21.08".into()),
        video_only: true,
        itag: 243,
        bitrate: 250_000,
        width: 640,
        height: 360,
        fps: 25,
        ..Default::default()
    });
    streams.audio_streams.push(PipedStream {
        mime_type: Some("audio/webm".into()),
        codec: Some("opus".into()),
        itag: 251,
        bitrate: 140_000,
        ..Default::default()
    });
    let mut formats = formats();
    formats.push(format(243, 1_900, "video/webm", 36_000, &[5_000, 5_000]));
    formats.push(format(251, 2_000, "audio/webm", 17_000, &[5_000, 5_000]));
    let xml = build_sabr_mpd(&formats, &streams, SID, PROXY_BASE, Some(SECRET), NOW)
        .expect("the streams carry video and audio");
    let sets: Vec<&str> = xml
        .lines()
        .filter(|line| line.starts_with("<AdaptationSet"))
        .collect();
    assert_eq!(
        sets,
        vec![
            "<AdaptationSet contentType=\"video\" mimeType=\"video/mp4\">",
            "<AdaptationSet contentType=\"video\" mimeType=\"video/webm\">",
            "<AdaptationSet contentType=\"audio\" mimeType=\"audio/mp4\">",
            "<AdaptationSet contentType=\"audio\" mimeType=\"audio/webm\">",
        ],
        "one set per container: {xml}"
    );
    let sections: Vec<&str> = xml.split("<AdaptationSet").skip(1).collect();
    assert!(
        sections[0].contains("id=\"137\"") && !sections[0].contains("id=\"243\""),
        "the MP4 video set holds only MP4: {xml}"
    );
    assert!(
        sections[1].contains("id=\"243\"") && !sections[1].contains("id=\"137\""),
        "the WebM video set holds only WebM: {xml}"
    );
    assert!(
        sections[3].contains("id=\"251\"") && !sections[3].contains("id=\"140\""),
        "the WebM audio set holds only WebM: {xml}"
    );
    assert!(
        xml.contains("<Representation id=\"243\" codecs=\"vp09.00.21.08\" bandwidth=\"250000\""),
        "the nominal bitrate wins over the pushed header's: {xml}"
    );
}

#[test]
fn a_complete_session_is_not_incomplete() {
    assert_eq!(incomplete_reason(&formats(), &streams()), None);
}

#[test]
fn a_session_without_audio_yet_is_incomplete() {
    let video_only: Vec<_> = formats()
        .into_iter()
        .filter(|f| f.key.itag != 140)
        .collect();
    let reason = incomplete_reason(&video_only, &streams()).expect("incomplete");
    assert!(reason.contains("no audio"), "{reason}");
}

#[test]
fn a_session_stuck_at_the_bottom_of_the_ladder_is_incomplete() {
    let mut streams = streams();
    streams.video_streams.push(PipedStream {
        url: Some("https://www.youtube.com/videoplayback?itag=394".into()),
        mime_type: Some("video/mp4".into()),
        codec: Some("av01.0.00M.08".into()),
        video_only: true,
        itag: 394,
        bitrate: 80_000,
        width: 256,
        height: 144,
        fps: 30,
        ..Default::default()
    });
    let low = vec![
        format(394, 1_700, "video/mp4", 80_000, &[5_000, 5_000]),
        format(140, 1_600, "audio/mp4", 128_000, &[6_000, 4_000]),
    ];
    let reason = incomplete_reason(&low, &streams).expect("incomplete");
    assert!(reason.contains("144p"), "{reason}");
    // A format without an init cannot play, so it does not count.
    let mut no_init = formats();
    no_init.retain(|f| f.key.itag != 18);
    no_init[0].has_init = false;
    let reason = incomplete_reason(&no_init, &streams).expect("incomplete");
    assert!(reason.contains("no video"), "{reason}");
}

#[test]
fn an_audio_only_video_needs_no_video_track() {
    let mut streams = streams();
    streams.video_streams.clear();
    let audio = vec![format(140, 1_600, "audio/mp4", 128_000, &[6_000, 4_000])];
    assert_eq!(incomplete_reason(&audio, &streams), None);
}

#[test]
fn a_session_that_delivered_a_dub_is_incomplete() {
    let mut streams = streams();
    let audio = |lm: &str, kind: &str, name: &str| PipedStream {
        mime_type: Some("audio/webm".into()),
        codec: Some("opus".into()),
        itag: 251,
        bitrate: 130_000,
        last_modified: Some(lm.into()),
        audio_track_type: Some(kind.into()),
        audio_track_name: Some(name.into()),
        ..Default::default()
    };
    streams.audio_streams = vec![
        audio("1600", "DUBBED", "Bangla"),
        audio("1700", "ORIGINAL", "English (US) original"),
    ];
    let video = format(137, 1_700, "video/mp4", 4_000_000, &[5_000, 5_000]);
    let dub = vec![
        video.clone(),
        format(251, 1_600, "audio/webm", 130_000, &[6_000, 4_000]),
    ];
    let reason = incomplete_reason(&dub, &streams).expect("a dub is incomplete");
    assert!(
        reason.contains("dubbed") && reason.contains("Bangla"),
        "{reason}"
    );
    let original = vec![
        video,
        format(251, 1_700, "audio/webm", 130_000, &[6_000, 4_000]),
    ];
    assert_eq!(
        incomplete_reason(&original, &streams),
        None,
        "the original (same itag, its own lastModified) is fine"
    );
}
