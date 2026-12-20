//! Unit tests of the public Twitch live state.

use api::LiveStatus;

use crate::twitch_public::{PublicChannel, from_status};

#[test]
fn a_live_status_becomes_the_live_view() {
    let status = LiveStatus {
        channel_id: "caedrel".to_string(),
        live: true,
        title: Some("Climbing".to_string()),
        viewers: Some(4200),
        started_ms: Some(1_795_156_731_000),
        name: Some("Caedrel".to_string()),
        ..LiveStatus::default()
    };
    match from_status("caedrel", Some(status)) {
        PublicChannel::Live(view) => {
            assert_eq!(view.login, "caedrel", "the login is kept");
            assert_eq!(view.name, "Caedrel", "the display name is used");
            assert_eq!(view.title, "Climbing", "the title is used");
            assert_eq!(view.viewers, 4200, "the viewer count is used");
        }
        other => panic!("a live status is live, got {other:?}"),
    }
}

#[test]
fn offline_and_missing_answers_are_not_live() {
    let offline = LiveStatus {
        channel_id: "someone".to_string(),
        ..LiveStatus::default()
    };
    assert!(
        matches!(
            from_status("someone", Some(offline)),
            PublicChannel::Offline
        ),
        "an offline status is offline"
    );
    assert!(
        matches!(from_status("someone", None), PublicChannel::Unanswered),
        "no answer is unanswered"
    );
}

#[test]
fn a_live_status_without_a_name_falls_back_to_the_login() {
    let status = LiveStatus {
        channel_id: "quiet".to_string(),
        live: true,
        ..LiveStatus::default()
    };
    match from_status("quiet", Some(status)) {
        PublicChannel::Live(view) => assert_eq!(view.name, "quiet", "the login names it"),
        other => panic!("a live status is live, got {other:?}"),
    }
}
