use api::{TranscriptCue, TranscriptTrack};

use super::*;

fn track(code: &str, auto: bool) -> TranscriptTrack {
    TranscriptTrack {
        code: code.to_owned(),
        name: format!("{code} <name>"),
        auto_generated: auto,
    }
}

fn transcript() -> Transcript {
    Transcript {
        track: track("en", false),
        tracks: vec![track("en", false), track("de", true)],
        cues: vec![
            TranscriptCue {
                start_ms: 1_500,
                end_ms: 3_000,
                text: "Hello <there>".to_owned(),
            },
            TranscriptCue {
                start_ms: 3_725_000,
                end_ms: 3_726_000,
                text: "an hour later".to_owned(),
            },
        ],
    }
}

#[test]
fn the_slot_loads_the_section_in_place() {
    let html = transcript_slot("dQw4w9WgXcQ").into_string();
    assert!(html.contains(r#"id="transcript""#));
    assert!(html.contains(r#"hx-get="/ui/transcript?v=dQw4w9WgXcQ""#));
    assert!(html.contains(r##"hx-target="#transcript""##));
    assert!(
        html.contains(r#"href="/ui/transcript?v=dQw4w9WgXcQ""#),
        "works without JS"
    );
}

#[test]
fn lines_link_their_time_and_seek_in_place() {
    let html = transcript_section("dQw4w9WgXcQ", &transcript()).into_string();
    assert!(
        html.contains(r#"href="/ui/watch?v=dQw4w9WgXcQ&amp;t=1""#),
        "{html}"
    );
    assert!(html.contains(r#"data-seek="1" data-seek-video="dQw4w9WgXcQ""#));
    assert!(html.contains(r#"data-seek="3725""#));
    assert!(html.contains("Hello &lt;there&gt;"), "text is escaped");
    assert!(html.contains("1:02:05"), "hours are shown");
}

#[test]
fn other_languages_are_offered_but_not_the_current_one() {
    let html = transcript_section("dQw4w9WgXcQ", &transcript()).into_string();
    assert!(html.contains(r#"hx-get="/ui/transcript?v=dQw4w9WgXcQ&amp;lang=de""#));
    assert!(!html.contains("lang=en"), "{html}");
    assert!(html.contains("de &lt;name&gt; (auto)"));
}

#[test]
fn a_message_replaces_the_lines() {
    let html = transcript_message("This video has no transcript.").into_string();
    assert!(html.contains("This video has no transcript."));
    assert!(!html.contains("transcript-lines"));
}
