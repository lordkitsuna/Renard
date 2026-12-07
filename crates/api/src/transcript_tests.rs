use serde_json::json;

use super::*;

fn subtitle(code: &str, auto: bool) -> Subtitle {
    Subtitle {
        url: Some(format!(
            "https://www.youtube.com/api/timedtext?v=x&lang={code}"
        )),
        mime_type: Some("text/vtt".to_owned()),
        name: Some(format!("{code} name")),
        code: Some(code.to_owned()),
        auto_generated: auto,
    }
}

#[test]
fn json3_lines_are_collapsed_and_empty_events_dropped() {
    let document = json!({ "wireMagic": "pb3", "events": [
        { "tStartMs": 0, "dDurationMs": 5000, "id": 1, "wpWinPosId": 1 },
        { "tStartMs": 1200, "dDurationMs": 2000,
          "segs": [ { "utf8": "We're no" }, { "utf8": " strangers\n to love" } ] },
        { "tStartMs": 3100, "aAppend": 1, "segs": [ { "utf8": "\n" } ] },
        { "tStartMs": 400, "dDurationMs": 700, "segs": [ { "utf8": "[Music]" } ] }
    ] });
    let cues = parse_json3(&document);
    assert_eq!(
        cues,
        vec![
            TranscriptCue {
                start_ms: 400,
                end_ms: 1100,
                text: "[Music]".to_owned()
            },
            TranscriptCue {
                start_ms: 1200,
                end_ms: 3200,
                text: "We're no strangers to love".to_owned(),
            },
        ]
    );
}

#[test]
fn json3_without_events_is_empty() {
    assert!(parse_json3(&json!({})).is_empty());
    assert!(parse_json3(&json!({ "events": "nope" })).is_empty());
}

#[test]
fn the_fmt_parameter_is_replaced() {
    assert_eq!(
        json3_url("https://www.youtube.com/api/timedtext?v=a&fmt=vtt&lang=en"),
        "https://www.youtube.com/api/timedtext?v=a&lang=en&fmt=json3"
    );
    assert_eq!(
        json3_url("https://www.youtube.com/api/timedtext"),
        "https://www.youtube.com/api/timedtext?fmt=json3"
    );
}

#[test]
fn track_choice_prefers_people_then_english() {
    let tracks = vec![
        subtitle("de", true),
        subtitle("en", true),
        subtitle("fr", false),
        subtitle("en-GB", false),
    ];
    assert_eq!(choose_track(&tracks, None), Some(3), "human English first");
    let tracks = vec![
        subtitle("de", true),
        subtitle("fr", false),
        subtitle("en", true),
    ];
    assert_eq!(choose_track(&tracks, None), Some(1), "then any human track");
    let tracks = vec![subtitle("de", true), subtitle("en", true)];
    assert_eq!(
        choose_track(&tracks, None),
        Some(1),
        "then generated English"
    );
    assert_eq!(choose_track(&[subtitle("de", true)], None), Some(0));
    assert_eq!(choose_track(&[], None), None);
}

#[test]
fn a_requested_language_wins_or_is_missing() {
    let tracks = vec![
        subtitle("en", false),
        subtitle("de", true),
        subtitle("de", false),
    ];
    assert_eq!(choose_track(&tracks, Some("de")), Some(2), "human German");
    assert_eq!(choose_track(&tracks, Some("ja")), None);
    assert_eq!(
        choose_track(&tracks, Some("")),
        Some(0),
        "empty means default"
    );
}

#[test]
fn tracks_without_url_or_code_are_skipped() {
    let mut no_url = subtitle("en", false);
    no_url.url = None;
    let mut no_code = subtitle("en", false);
    no_code.code = None;
    assert_eq!(
        choose_track(&[no_url, no_code, subtitle("de", true)], None),
        Some(2)
    );
}
