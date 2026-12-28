//! Unit tests for the DASH manifest builder.

use super::*;

/// The configured public proxy base the tests build against.
const PROXY_BASE: &str = "http://127.0.0.1:8080/proxy";

/// A usable video-only adaptive stream with the given itag and bitrate.
fn video_stream(itag: i32, bitrate: i32) -> PipedStream {
    PipedStream {
        url: Some(format!("/proxy/video/{itag}?token=abc")),
        mime_type: Some("video/mp4".into()),
        codec: Some("avc1.640028".into()),
        video_only: true,
        itag,
        bitrate,
        init_start: 0,
        init_end: 999,
        index_start: 1000,
        index_end: 2000,
        width: 1280,
        height: 720,
        fps: 30,
        ..Default::default()
    }
}

/// A usable audio-only adaptive stream; `locale` is None when unknown.
fn audio_stream(itag: i32, locale: Option<&str>) -> PipedStream {
    PipedStream {
        url: Some(format!("/proxy/audio/{itag}?token=abc")),
        mime_type: Some("audio/mp4".into()),
        codec: Some("mp4a.40.2".into()),
        video_only: false,
        itag,
        bitrate: 128_000,
        init_start: 0,
        init_end: 99,
        index_start: 100,
        index_end: 200,
        audio_track_locale: locale.map(str::to_string),
        ..Default::default()
    }
}

/// A VOD Streams with the given adaptive lists and a 600 s duration.
fn vod_streams(video: Vec<PipedStream>, audio: Vec<PipedStream>) -> Streams {
    Streams {
        video_streams: video,
        audio_streams: audio,
        duration: 600,
        ..Default::default()
    }
}

/// The MPD of one usable video and one usable audio stream.
fn basic_mpd() -> String {
    build_mpd(
        &vod_streams(
            vec![video_stream(137, 2_500_000)],
            vec![audio_stream(140, None)],
        ),
        PROXY_BASE,
    )
    .expect("basic streams build an MPD")
}

fn parsed(xml: &str) -> roxmltree::Document<'_> {
    roxmltree::Document::parse(xml).expect("well-formed XML")
}

fn adaptations<'a>(doc: &'a roxmltree::Document<'a>) -> Vec<roxmltree::Node<'a, 'a>> {
    doc.descendants()
        .filter(|node| node.has_tag_name("AdaptationSet"))
        .collect()
}

fn representations<'a>(doc: &'a roxmltree::Document<'a>) -> Vec<roxmltree::Node<'a, 'a>> {
    doc.descendants()
        .filter(|node| node.has_tag_name("Representation"))
        .collect()
}

#[test]
fn xml_escape_escapes_all_five() {
    assert_eq!(xml_escape("&<>'\""), "&amp;&lt;&gt;&apos;&quot;");
    assert_eq!(xml_escape("plain"), "plain");
}

#[test]
fn mpd_is_well_formed_and_static_on_demand() {
    let xml = basic_mpd();
    let doc = parsed(&xml);
    let mpd = doc
        .descendants()
        .find(|node| node.has_tag_name("MPD"))
        .expect("MPD root");
    assert_eq!(mpd.attribute("type").expect("type"), "static");
    let profiles = mpd.attribute("profiles").expect("profiles");
    assert!(profiles.contains("isoff-on-demand"));
    let periods: Vec<_> = doc
        .descendants()
        .filter(|node| node.has_tag_name("Period"))
        .collect();
    assert_eq!(periods.len(), 1);
}

#[test]
fn mpd_groups_video_and_audio_adaptation_sets() {
    let xml = basic_mpd();
    let doc = parsed(&xml);
    let types: Vec<&str> = adaptations(&doc)
        .iter()
        .map(|node| node.attribute("contentType").expect("contentType"))
        .collect();
    assert_eq!(types, ["video", "audio"]);
    // A second video-only stream with the same MIME and codec family joins
    // the existing set instead of opening a new one.
    let streams = vod_streams(
        vec![video_stream(137, 2_500_000), video_stream(135, 1_000_000)],
        vec![audio_stream(140, None)],
    );
    let xml = build_mpd(&streams, PROXY_BASE).expect("builds");
    let doc = parsed(&xml);
    assert_eq!(adaptations(&doc).len(), 2);
}

#[test]
fn mpd_representation_has_ranges_bandwidth_and_baseurl() {
    let xml = basic_mpd();
    let doc = parsed(&xml);
    let reps = representations(&doc);
    let rep = reps
        .iter()
        .find(|node| node.attribute("id") == Some("137"))
        .expect("video representation");
    assert_eq!(rep.attribute("bandwidth"), Some("2500000"));
    assert_eq!(rep.attribute("codecs"), Some("avc1.640028"));
    assert_eq!(rep.attribute("width"), Some("1280"));
    assert_eq!(rep.attribute("height"), Some("720"));
    assert_eq!(rep.attribute("frameRate"), Some("30"));
    let base_url = rep
        .children()
        .find(|node| node.has_tag_name("BaseURL"))
        .expect("BaseURL");
    assert_eq!(base_url.text(), Some("/proxy/video/137?token=abc"));
    let segment_base = rep
        .children()
        .find(|node| node.has_tag_name("SegmentBase"))
        .expect("SegmentBase");
    assert_eq!(segment_base.attribute("indexRange"), Some("1000-2000"));
    let init = segment_base
        .children()
        .find(|node| node.has_tag_name("Initialization"))
        .expect("Initialization");
    assert_eq!(init.attribute("range"), Some("0-999"));
}

#[test]
fn mpd_skips_muxed_and_rangeless_and_unsafe_urls() {
    let mut muxed = video_stream(18, 1_000_000);
    muxed.video_only = false;
    let mut unsafe_url = video_stream(22, 1_000_000);
    unsafe_url.url = Some("javascript:alert(1)".into());
    let mut bad_range = video_stream(37, 1_000_000);
    bad_range.init_start = 10;
    bad_range.init_end = 5;
    let streams = vod_streams(
        vec![muxed, unsafe_url, bad_range, video_stream(137, 2_500_000)],
        vec![],
    );
    let xml = build_mpd(&streams, PROXY_BASE).expect("the usable stream builds");
    let doc = parsed(&xml);
    let reps = representations(&doc);
    let ids: Vec<&str> = reps
        .iter()
        .map(|node| node.attribute("id").expect("id"))
        .collect();
    assert_eq!(ids, ["137"]);
    // Nothing usable at all gives no MPD.
    let mut no_adaptive = video_stream(18, 1_000_000);
    no_adaptive.video_only = false;
    let mut no_url = video_stream(22, 1_000_000);
    no_url.url = None;
    assert!(build_mpd(&vod_streams(vec![no_adaptive, no_url], vec![]), PROXY_BASE).is_none());
}

#[test]
fn mpd_dedupes_duplicate_itags() {
    let streams = vod_streams(
        vec![video_stream(137, 2_500_000), video_stream(137, 3_000_000)],
        vec![],
    );
    let xml = build_mpd(&streams, PROXY_BASE).expect("builds");
    let doc = parsed(&xml);
    let reps = representations(&doc);
    let ids: Vec<&str> = reps
        .iter()
        .map(|node| node.attribute("id").expect("id"))
        .collect();
    assert_eq!(ids, ["137"]);
}

#[test]
fn mpd_escapes_ampersands_in_urls() {
    let mut stream = video_stream(137, 2_500_000);
    stream.url = Some("/proxy/video/137?token=a&b=c".into());
    let xml = build_mpd(&vod_streams(vec![stream], vec![]), PROXY_BASE).expect("builds");
    assert!(xml.contains("/proxy/video/137?token=a&amp;b=c"));
    // The escaped text round-trips back to the original URL.
    let doc = parsed(&xml);
    let base_url = doc
        .descendants()
        .find(|node| node.has_tag_name("BaseURL"))
        .expect("BaseURL");
    assert_eq!(base_url.text(), Some("/proxy/video/137?token=a&b=c"));
}

#[test]
fn mpd_duration_formats_seconds() {
    let xml = basic_mpd();
    assert!(xml.contains("mediaPresentationDuration=\"PT600S\""));
    let mut streams = vod_streams(vec![video_stream(137, 2_500_000)], vec![]);
    streams.duration = -1;
    let xml = build_mpd(&streams, PROXY_BASE).expect("builds");
    assert!(!xml.contains("mediaPresentationDuration"));
}

#[test]
fn mpd_audio_lang_only_when_known() {
    let xml = basic_mpd();
    let doc = parsed(&xml);
    let sets = adaptations(&doc);
    let audio = sets
        .iter()
        .find(|node| node.attribute("contentType") == Some("audio"))
        .expect("audio set");
    assert!(audio.attribute("lang").is_none());
    let streams = vod_streams(
        vec![video_stream(137, 2_500_000)],
        vec![audio_stream(140, Some("en"))],
    );
    let xml = build_mpd(&streams, PROXY_BASE).expect("builds");
    let doc = parsed(&xml);
    let sets = adaptations(&doc);
    let audio = sets
        .iter()
        .find(|node| node.attribute("contentType") == Some("audio"))
        .expect("audio set");
    assert_eq!(audio.attribute("lang"), Some("en"));
    let video = sets
        .iter()
        .find(|node| node.attribute("contentType") == Some("video"))
        .expect("video set");
    assert!(video.attribute("lang").is_none());
}

#[test]
fn mpd_adaptation_sets_have_mime_type_without_params() {
    let mut stream = video_stream(137, 2_500_000);
    stream.mime_type = Some("video/mp4; codecs=\"avc1.640028\"".into());
    let mut audio = audio_stream(140, None);
    audio.mime_type = Some("audio/mp4; codecs=\"mp4a.40.2\"".into());
    let xml = build_mpd(&vod_streams(vec![stream], vec![audio]), PROXY_BASE).expect("builds");
    let doc = parsed(&xml);
    let mimes: Vec<&str> = adaptations(&doc)
        .iter()
        .map(|node| node.attribute("mimeType").expect("mimeType"))
        .collect();
    assert_eq!(mimes, ["video/mp4", "audio/mp4"]);
}

#[test]
fn mpd_splits_sets_by_container() {
    let mut webm = video_stream(160, 2_000_000);
    webm.mime_type = Some("video/webm".into());
    webm.codec = Some("vp9".into());
    let streams = vod_streams(vec![video_stream(137, 2_500_000), webm], vec![]);
    let xml = build_mpd(&streams, PROXY_BASE).expect("builds");
    let doc = parsed(&xml);
    let sets = adaptations(&doc);
    assert_eq!(sets.len(), 2, "one set per container");
    let mimes: Vec<&str> = sets
        .iter()
        .map(|node| node.attribute("mimeType").expect("mimeType"))
        .collect();
    assert_eq!(mimes, ["video/mp4", "video/webm"]);
    // Each set carries exactly its own representation; containers never mix.
    for set in &sets {
        let reps: Vec<&str> = set
            .children()
            .filter(|node| node.has_tag_name("Representation"))
            .map(|node| node.attribute("id").expect("id"))
            .collect();
        assert_eq!(reps.len(), 1);
    }
}

#[test]
fn mpd_skips_unknown_mime_types() {
    let mut unknown = video_stream(137, 2_500_000);
    unknown.mime_type = Some("video/x-matroska".into());
    let streams = vod_streams(
        vec![unknown.clone(), video_stream(135, 1_000_000)],
        vec![audio_stream(140, None)],
    );
    let xml = build_mpd(&streams, PROXY_BASE).expect("the usable streams build");
    let doc = parsed(&xml);
    let ids: Vec<&str> = representations(&doc)
        .iter()
        .map(|node| node.attribute("id").expect("id"))
        .collect();
    assert_eq!(ids, ["135", "140"]);
    // A video with only unknown MIME types gives no MPD.
    let only_unknown = vod_streams(vec![unknown], vec![]);
    assert!(build_mpd(&only_unknown, PROXY_BASE).is_none());
}

#[test]
fn mpd_audio_channel_config_precedes_base_url() {
    let xml = basic_mpd();
    let doc = parsed(&xml);
    let rep = representations(&doc)
        .into_iter()
        .find(|node| node.attribute("id") == Some("140"))
        .expect("audio representation");
    let order: Vec<&str> = rep.children().map(|node| node.tag_name().name()).collect();
    assert_eq!(
        order,
        ["AudioChannelConfiguration", "BaseURL", "SegmentBase"]
    );
}

#[test]
fn mpd_accepts_only_proxy_urls() {
    fn url_stream(itag: i32, url: &str) -> PipedStream {
        let mut stream = video_stream(itag, 1_000_000);
        stream.url = Some(url.to_string());
        stream
    }
    let streams = vod_streams(
        vec![
            url_stream(137, "/proxy/video/137?token=abc"),
            url_stream(160, "http://127.0.0.1:8080/proxy/video/160?token=abc"),
            url_stream(22, "https://other.host/x"),
            url_stream(37, "http://127.0.0.1:9/x"),
            url_stream(43, "//evil"),
            url_stream(50, "javascript:alert(1)"),
        ],
        vec![],
    );
    let xml = build_mpd(&streams, PROXY_BASE).expect("the proxy URLs build");
    let doc = parsed(&xml);
    let ids: Vec<&str> = representations(&doc)
        .iter()
        .map(|node| node.attribute("id").expect("id"))
        .collect();
    assert_eq!(ids, ["137", "160"]);
}

/// An audio stream on a named track ("ORIGINAL" or "DUBBED").
fn track_stream(itag: i32, locale: &str, kind: &str) -> PipedStream {
    PipedStream {
        // YouTube shares one track id across a track's itags.
        audio_track_id: Some(format!("{locale}.{kind}")),
        audio_track_type: Some(kind.to_string()),
        ..audio_stream(itag, Some(locale))
    }
}

#[test]
fn mpd_keeps_dubbed_audio_apart_and_marks_the_original_main() {
    let streams = vod_streams(
        vec![video_stream(137, 2_500_000)],
        vec![
            track_stream(141, "ja", "DUBBED"),
            track_stream(140, "en", "ORIGINAL"),
            track_stream(139, "de-DE", "DUBBED"),
        ],
    );
    let xml = build_mpd(&streams, PROXY_BASE).expect("builds");
    let doc = parsed(&xml);
    let audio: Vec<_> = adaptations(&doc)
        .into_iter()
        .filter(|node| node.attribute("contentType") == Some("audio"))
        .collect();
    assert_eq!(audio.len(), 3, "one set per language: {xml}");
    let role = |node: &roxmltree::Node| {
        node.children()
            .find(|child| child.has_tag_name("Role"))
            .and_then(|child| child.attribute("value"))
            .map(str::to_string)
    };
    assert_eq!(
        audio[0].attribute("lang"),
        Some("en"),
        "the original comes first"
    );
    assert_eq!(role(&audio[0]).as_deref(), Some("main"));
    for dub in &audio[1..] {
        assert_eq!(role(dub).as_deref(), Some("dub"), "{xml}");
    }
    let main_reps: Vec<_> = audio[0]
        .children()
        .filter(|child| child.has_tag_name("Representation"))
        .filter_map(|child| child.attribute("id"))
        .collect();
    assert_eq!(main_reps, vec!["140"], "no dub inside the original's set");
}

#[test]
fn mpd_single_audio_track_has_no_role() {
    let streams = vod_streams(
        vec![video_stream(137, 2_500_000)],
        vec![
            track_stream(140, "en", "ORIGINAL"),
            track_stream(251, "en", "ORIGINAL"),
        ],
    );
    let xml = build_mpd(&streams, PROXY_BASE).expect("builds");
    assert!(!xml.contains("<Role"), "{xml}");
}

#[test]
fn mpd_skips_formats_without_byte_ranges() {
    let unknown = |mut stream: PipedStream| {
        stream.init_start = -1;
        stream.init_end = -1;
        stream.index_start = -1;
        stream.index_end = -1;
        stream
    };
    let streams = vod_streams(
        vec![unknown(video_stream(137, 2_500_000))],
        vec![unknown(audio_stream(140, None))],
    );
    assert!(
        build_mpd(&streams, PROXY_BASE).is_none(),
        "no byte ranges anywhere: no MPD, the player takes its native path"
    );
}

#[test]
fn sabr_is_tried_only_when_preferred_and_not_declined() {
    // A SABR-only video has nothing else, whatever the rest says.
    assert!(sabr_wanted(true, false, true));
    assert!(sabr_wanted(false, true, false));
    assert!(!sabr_wanted(false, false, false));
    // Declined: the player's `?plain=1` recovery, or no trusted visitor.
    assert!(!sabr_wanted(false, true, true));
}

/// fix-plain-404: a signed-in web answer has SABR formats without links
/// and a muxed itag 18 with one; the plain manifest has nothing to offer,
/// so `?plain=1` must not take the plain path for it.
#[test]
fn a_muxed_link_alone_is_no_plain_manifest() {
    let sabr = |mut stream: PipedStream| {
        stream.url = Some(String::new());
        stream
    };
    let mut muxed = video_stream(18, 500_000);
    muxed.video_only = false;
    let signed_in = vod_streams(
        vec![sabr(video_stream(137, 2_500_000)), muxed],
        vec![sabr(audio_stream(140, None))],
    );
    assert!(signed_in.has_plain_links(), "the muxed format has a link");
    assert!(!has_plain_dash_links(&signed_in));
    assert!(build_mpd(&signed_in, PROXY_BASE).is_none());
    let plain = vod_streams(vec![video_stream(137, 2_500_000)], vec![]);
    assert!(has_plain_dash_links(&plain));
    let audio_only = vod_streams(vec![], vec![audio_stream(140, None)]);
    assert!(has_plain_dash_links(&audio_only));
}
