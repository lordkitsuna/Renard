use super::*;

fn stored() -> TwitchSession {
    TwitchSession {
        user_id: Uuid::nil(),
        login: "viewer<one>".to_owned(),
        updated_at: time::macros::datetime!(2026-12-07 10:00 UTC),
    }
}

#[test]
fn nothing_saved_offers_the_password_field_and_the_warning() {
    let html = section_body(None, false, "tok", None).into_string();
    assert!(html.contains(r#"id="twitch-adfree""#));
    assert!(html.contains("full access to your Twitch account"));
    assert!(html.contains(r#"type="password" name="token""#));
    assert!(html.contains(r#"autocomplete="off""#));
    assert!(html.contains("Save token"));
    assert!(!html.contains("/remove"));
}

#[test]
fn a_saved_token_shows_its_account_and_remove() {
    let html = section_body(Some(&stored()), false, "tok", None).into_string();
    assert!(
        html.contains("Saved for <strong>viewer&lt;one&gt;</strong> on 2026-12-07."),
        "{html}"
    );
    assert!(html.contains(r#"action="/ui/settings/twitch-session/remove""#));
    assert!(html.contains("Replace token"));
}

#[test]
fn an_unreadable_status_says_so() {
    let html = section_body(None, true, "tok", None).into_string();
    assert!(html.contains("cannot be read"));
}
