//! fix-dub-track: the `xtags` values below are the ones WEB and the
//! signed-in client sent for b1_yS1SeTvs on 2026-12-26 (format tags, no
//! account data).

use rustypipe::model::AudioTrackType;

use super::{XtagsTrack, xtags_track};

#[test]
fn the_protobuf_form_names_the_original_track() {
    assert_eq!(
        xtags_track("ChEKBWFjb250EghvcmlnaW5hbAoNCgRsYW5nEgVlbi1VUw"),
        XtagsTrack {
            track_type: Some(AudioTrackType::Original),
            lang: Some("en-US".to_owned()),
        }
    );
}

#[test]
fn the_protobuf_form_names_an_auto_dub() {
    assert_eq!(
        xtags_track("ChQKBWFjb250EgtkdWJiZWQtYXV0bwoKCgRsYW5nEgJ0YQ"),
        XtagsTrack {
            track_type: Some(AudioTrackType::DubbedAuto),
            lang: Some("ta".to_owned()),
        }
    );
}

#[test]
fn extra_tags_do_not_hide_the_track() {
    // acont=original, drc=1, lang=en-US (the stable-volume variant).
    let tagged = xtags_track("ChEKBWFjb250EghvcmlnaW5hbAoICgNkcmMSATEKDQoEbGFuZxIFZW4tVVM");
    assert_eq!(tagged.track_type, Some(AudioTrackType::Original));
    assert_eq!(tagged.lang.as_deref(), Some("en-US"));
}

#[test]
fn the_plain_form_still_reads() {
    let plain = xtags_track("acont=dubbed:lang=de-DE");
    assert_eq!(plain.track_type, Some(AudioTrackType::Dubbed));
    assert_eq!(plain.lang.as_deref(), Some("de-DE"));
}

#[test]
fn padding_and_garbage_are_harmless() {
    assert_eq!(
        xtags_track("ChEKBWFjb250EghvcmlnaW5hbAoNCgRsYW5nEgVlbi1VUw==").track_type,
        Some(AudioTrackType::Original),
        "padded base64 still decodes"
    );
    assert_eq!(xtags_track(""), XtagsTrack::default());
    assert_eq!(xtags_track("!!not base64!!"), XtagsTrack::default());
    // A length past the end of the input stops the reader.
    assert_eq!(xtags_track("Cv8B"), XtagsTrack::default());
}
