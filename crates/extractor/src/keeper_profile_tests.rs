use serde_json::json;

use super::{accept_language, profile_from_page};

#[test]
fn a_page_answer_becomes_the_browsers_profile() {
    let page = json!({
        "ua": "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) HeadlessChrome/160.0.0.0 Safari/537.36",
        "brands": [{"brand": "HeadlessChrome", "version": "160"}, {"brand": "Not.A/Brand", "version": "99"}],
        "fullVersionList": [{"brand": "Chromium", "version": "160.0.1.2"}],
        "fullVersion": "160.0.1.2",
        "platform": "Linux", "platformVersion": "", "architecture": "x86", "bitness": "64",
        "model": "", "mobile": false, "wow64": false, "formFactors": ["Desktop"],
        "memory": 8, "dpr": 1, "width": 1366, "height": 789,
        "zone": "America/Los_Angeles", "offset": -480, "languages": ["en-US", "en"],
    });
    let profile = profile_from_page(&page).expect("a profile");
    assert!(
        profile.user_agent.contains(" Chrome/160.0.0.0 "),
        "the headless marker is dropped: {}",
        profile.user_agent
    );
    assert_eq!(profile.brands[0], ("Chromium".to_owned(), "160".to_owned()));
    assert_eq!(profile.ua_version(), "160.0.0.0");
    assert_eq!(profile.device_memory_gb, 8);
    assert_eq!((profile.window_width, profile.window_height), (1366, 789));
    assert_eq!(profile.time_zone, "America/Los_Angeles");
    assert_eq!(profile.utc_offset_minutes, -480);
    assert_eq!(profile.accept_language, "en-US,en;q=0.9");
    assert_eq!(profile.pixel_ratio_text(), "1");
}

#[test]
fn a_page_not_on_youtube_yet_states_nothing() {
    assert_eq!(profile_from_page(&serde_json::Value::Null), None);
}

#[test]
fn languages_lose_a_tenth_of_quality_each() {
    let header = accept_language(["de-DE", "de", "en-US", "en"].into_iter());
    assert_eq!(header, "de-DE,de;q=0.9,en-US;q=0.8,en;q=0.7");
}

#[test]
fn the_default_profile_sends_the_captured_client_hints() {
    let hints = rustypipe::client::BrowserProfile::default().client_hints();
    let hint = |name: &str| {
        hints
            .iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| value.as_str())
    };
    assert_eq!(
        hint("sec-ch-ua"),
        Some(r#""Chromium";v="159", "Not/A)Brand";v="8""#)
    );
    assert_eq!(
        hint("sec-ch-ua-full-version-list"),
        Some(r#""Chromium";v="159.0.8154.58", "Not/A)Brand";v="8.0.0.0""#)
    );
    assert_eq!(hint("sec-ch-ua-form-factors"), Some(r#""Desktop""#));
    assert_eq!(hint("sec-ch-ua-mobile"), Some("?0"));
    assert_eq!(hint("sec-ch-ua-model"), Some(r#""""#));
    assert_eq!(hints.len(), 11);
}
