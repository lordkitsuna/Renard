//! Unit tests of the preferences shape: defaults, lenient reads, strict
//! all-or-nothing updates and the JSON form.

use serde_json::{Map, Value, json};

use super::*;

fn patch(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        _ => panic!("a patch is an object"),
    }
}

#[test]
fn defaults_serialize_in_camel_case() {
    assert_eq!(
        UiPrefs::default().to_value(),
        json!({
            "quality": null, "codec": "auto", "bufferSeconds": 10, "subtitles": null,
            "autoplayNext": false, "theme": "system", "feedHideWatched": false,
            "feedView": "newest", "collapseComments": false,
            "collapseDescription": false, "collapseRelated": false
        })
    );
}

#[test]
fn a_full_update_round_trips() {
    let mut prefs = UiPrefs::default();
    prefs
        .apply(&patch(json!({
            "quality": 1080, "codec": "vp9", "bufferSeconds": 60, "subtitles": "pt-BR",
            "autoplayNext": true, "theme": "light", "feedHideWatched": true,
            "feedView": "channel", "collapseComments": true,
            "collapseDescription": true, "collapseRelated": true
        })))
        .expect("valid");
    assert_eq!(prefs.quality, Some(1080));
    assert_eq!(prefs.codec, Codec::Vp9);
    assert_eq!(prefs.subtitles.as_deref(), Some("pt-BR"));
    assert_eq!(prefs.theme, Theme::Light);
    assert_eq!(prefs.feed_view, FeedView::Channel);
    assert_eq!(UiPrefs::from_stored(&prefs.to_value()), prefs);
}

#[test]
fn a_bad_key_rejects_the_whole_update() {
    let mut prefs = UiPrefs::default();
    for bad in [
        json!({"theme": "dark", "quality": 1000}),
        json!({"theme": "dark", "codec": "hevc"}),
        json!({"theme": "dark", "bufferSeconds": 5}),
        json!({"theme": "dark", "bufferSeconds": 121}),
        json!({"theme": "dark", "subtitles": "<script>"}),
        json!({"theme": "dark", "autoplayNext": "yes"}),
        json!({"theme": "dark", "nope": true}),
    ] {
        let error = prefs.apply(&patch(bad.clone())).expect_err("rejected");
        assert!(!error.message().is_empty(), "{bad}");
        assert_eq!(prefs, UiPrefs::default(), "nothing changed for {bad}");
    }
}

#[test]
fn auto_and_off_clear_quality_and_subtitles() {
    let mut prefs = UiPrefs {
        quality: Some(720),
        subtitles: Some("en".to_owned()),
        ..UiPrefs::default()
    };
    prefs
        .apply(&patch(json!({"quality": "auto", "subtitles": "off"})))
        .expect("valid");
    assert_eq!((prefs.quality, prefs.subtitles), (None, None));
}

#[test]
fn stored_rows_are_read_leniently() {
    let prefs = UiPrefs::from_stored(&json!({
        "theme": "dark", "quality": 9999, "codec": 3, "unknown": 1, "autoplayNext": true
    }));
    assert_eq!(prefs.theme, Theme::Dark);
    assert!(prefs.autoplay_next);
    assert_eq!(prefs.quality, None, "an invalid value keeps its default");
    assert_eq!(prefs.codec, Codec::Auto);
    assert_eq!(UiPrefs::from_stored(&json!("garbage")), UiPrefs::default());
}
