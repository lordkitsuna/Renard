use super::*;

fn account() -> TwitchAccountView {
    TwitchAccountView {
        login: "viewer_one".to_owned(),
        display_name: "Viewer<One>".to_owned(),
        scopes: "user:write:chat".to_owned(),
        expires_at: time::OffsetDateTime::UNIX_EPOCH,
    }
}

fn pending(uri: &str) -> TwitchPanel {
    TwitchPanel::Pending {
        link_id: "link-123".to_owned(),
        user_code: "ABCD-EFGH".to_owned(),
        uri: uri.to_owned(),
        notice: None,
    }
}

#[test]
fn activation_links_stay_on_twitch() {
    assert_eq!(
        activation_uri("https://www.twitch.tv/activate?device-code=X"),
        "https://www.twitch.tv/activate?device-code=X"
    );
    assert_eq!(
        activation_uri("https://id.twitch.tv/x"),
        "https://id.twitch.tv/x"
    );
    for bad in [
        "https://evil.example/activate",
        "http://www.twitch.tv/activate",
        "https://www.twitch.tv.evil.example/",
        "javascript:alert(1)",
        "https://www.twitch.tv/a\"onmouseover=x",
    ] {
        assert_eq!(activation_uri(bad), DEFAULT_ACTIVATE_URI, "{bad}");
    }
}

#[test]
fn unlinked_section_offers_the_link_button() {
    let html = section_body(None, false, "tok", &TwitchPanel::Plain).into_string();
    assert!(html.contains(r#"id="twitch""#));
    assert!(html.contains(r#"action="/ui/settings/twitch/link""#));
    assert!(html.contains(r#"value="tok""#));
    assert!(!html.contains("/unlink"));
}

#[test]
fn linked_section_names_the_account_and_offers_unlink() {
    let html = section_body(Some(&account()), false, "tok", &TwitchPanel::Plain).into_string();
    assert!(html.contains("Linked as"));
    assert!(html.contains("Viewer&lt;One&gt;"));
    assert!(html.contains("viewer_one"));
    assert!(html.contains(r#"action="/ui/settings/twitch/unlink""#));
    assert!(!html.contains(r#"action="/ui/settings/twitch/link""#));
}

#[test]
fn pending_section_shows_the_code_and_the_check_form() {
    let html = section_body(
        None,
        false,
        "tok",
        &pending("https://www.twitch.tv/activate"),
    )
    .into_string();
    assert!(html.contains("ABCD-EFGH"));
    assert!(html.contains(r#"href="https://www.twitch.tv/activate""#));
    assert!(html.contains(r#"rel="noopener noreferrer""#));
    assert!(html.contains(r#"action="/ui/settings/twitch/check""#));
    assert!(html.contains(r#"name="link" value="link-123""#));
    assert!(html.contains("Start over"));
}

#[test]
fn pending_section_never_links_a_foreign_uri() {
    let html = section_body(None, false, "tok", &pending("https://evil.example/x")).into_string();
    assert!(!html.contains("evil.example"));
    assert!(html.contains(DEFAULT_ACTIVATE_URI));
}

#[test]
fn unreadable_link_says_so() {
    let html = section_body(None, true, "tok", &TwitchPanel::Plain).into_string();
    assert!(html.contains("cannot be read"));
    assert!(!html.contains("<form"));
}

#[test]
fn send_box_for_a_linked_viewer_posts_through_htmx() {
    let notice = Notice {
        ok: false,
        text: "Slow down.".to_owned(),
    };
    let html = send_box("some_chan", "tok", Some(&account()), Some(&notice), true).into_string();
    assert!(html.contains(r#"hx-post="/ui/tw/some_chan/chat""#));
    assert!(html.contains(r#"action="/ui/tw/some_chan/chat""#));
    assert!(html.contains(r#"maxlength="500""#));
    assert!(html.contains("Chat as Viewer&lt;One&gt;"));
    assert!(html.contains("autofocus"));
    assert!(html.contains(r#"class="form-error""#));
}

#[test]
fn send_box_without_a_link_points_to_settings() {
    let html = send_box("some_chan", "tok", None, None, false).into_string();
    assert!(html.contains(r#"href="/ui/settings#twitch""#));
    assert!(!html.contains("<form"));
    let linked = send_box("some_chan", "tok", Some(&account()), None, false).into_string();
    assert!(!linked.contains("autofocus"));
}
