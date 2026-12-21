//! Unit tests of the preferences form: the patches built from form fields
//! and the section markup.

use std::collections::HashMap;

use serde_json::json;

use super::*;

fn fields(pairs: &[(&str, &str)]) -> HashMap<String, String> {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect()
}

#[test]
fn the_settings_form_becomes_a_full_patch() {
    let patch = settings_patch(&fields(&[
        ("csrf", "x"),
        ("quality", "1080"),
        ("codec", "vp9"),
        ("bufferSeconds", "30"),
        ("subtitles", " en "),
        ("theme", "dark"),
        ("feedView", "channel"),
        ("autoplayNext", "on"),
    ]));
    assert_eq!(
        Value::Object(patch.clone()),
        json!({
            "quality": 1080, "codec": "vp9", "bufferSeconds": 30, "subtitles": "en",
            "theme": "dark", "feedView": "channel", "autoplayNext": true,
            "feedHideWatched": false, "collapseComments": false,
            "collapseDescription": false, "collapseRelated": false
        })
    );
    let mut prefs = UiPrefs::default();
    prefs.apply(&patch).expect("a valid form");
    assert_eq!(prefs.quality, Some(1080));
    assert!(prefs.autoplay_next);
}

#[test]
fn the_player_may_change_only_its_own_keys() {
    let patch = player_patch(&fields(&[("csrf", "x"), ("quality", "720")])).expect("allowed");
    assert_eq!(Value::Object(patch), json!({"quality": 720}));
    let patch = player_patch(&fields(&[("autoplayNext", "0")])).expect("allowed");
    assert_eq!(Value::Object(patch), json!({"autoplayNext": false}));
    assert!(player_patch(&fields(&[("theme", "dark")])).is_none());
    assert!(
        player_patch(&fields(&[("csrf", "x")])).is_none(),
        "nothing to change"
    );
}

#[test]
fn the_section_shows_the_current_values() {
    let prefs = UiPrefs {
        quality: Some(480),
        theme: Theme::Light,
        subtitles: Some("de".to_owned()),
        feed_hide_watched: true,
        ..UiPrefs::default()
    };
    let page = section_body(&prefs, "token", None).into_string();
    assert!(
        page.contains(r#"<option value="480" selected>480p</option>"#),
        "{page}"
    );
    assert!(
        page.contains(r#"<option value="light" selected>"#),
        "{page}"
    );
    assert!(page.contains(r#"value="de""#), "{page}");
    assert!(
        page.contains(r#"<input type="checkbox" name="feedHideWatched" checked>"#),
        "{page}"
    );
    assert!(page.contains(r#"action="/ui/settings/preferences""#));
}

#[test]
fn subtitles_are_picked_from_a_language_list() {
    let page = section_body(&UiPrefs::default(), "token", None).into_string();
    assert!(
        page.contains(r#"<select name="subtitles">"#),
        "a picker: {page}"
    );
    assert!(
        page.contains(r#"<option value="off" selected>Off</option>"#),
        "off by default: {page}"
    );
    assert!(
        page.contains(r#"<option value="en">English</option>"#),
        "{page}"
    );
    let german = UiPrefs {
        subtitles: Some("de".to_owned()),
        ..UiPrefs::default()
    };
    let page = section_body(&german, "token", None).into_string();
    assert!(
        page.contains(r#"<option value="de" selected>German</option>"#),
        "{page}"
    );
    let rare = UiPrefs {
        subtitles: Some("haw".to_owned()),
        ..UiPrefs::default()
    };
    let page = section_body(&rare, "token", None).into_string();
    assert!(
        page.contains(r#"<option value="haw" selected>haw</option>"#),
        "a saved tag outside the list stays selected: {page}"
    );
}
