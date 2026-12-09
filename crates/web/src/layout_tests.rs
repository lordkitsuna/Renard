//! Unit tests of the layout shell.

use maud::html;

use crate::layout::{SessionView, layout};

fn body() -> maud::Markup {
    html! {
        p { "body" }
    }
}

fn view() -> SessionView {
    SessionView {
        username: "alice".to_string(),
        csrf: "tok123".to_string(),
        theme: api::Theme::System,
    }
}

#[test]
fn layout_has_doctype_lang_viewport_and_stylesheet_link() {
    let page = layout("Title", None, "", body()).into_string();
    let lower = page.to_lowercase();
    assert!(lower.starts_with("<!doctype html>"), "doctype: {page}");
    assert!(page.contains("lang=\"en\""), "lang: {page}");
    assert!(page.contains("name=\"viewport\""), "viewport: {page}");
    assert!(
        page.contains("/ui/static/app.css?v="),
        "stylesheet link: {page}"
    );
}

#[test]
fn layout_contains_no_inline_script_style_or_event_attributes() {
    let page = layout("Title", Some(&view()), "", body()).into_string();
    // One external htmx tag is allowed; nothing else may appear.
    let start = page
        .find("<script")
        .expect("the external script tag: {page}");
    let end = page.find("</script>").expect("the script end tag: {page}");
    let tag = &page[start..end];
    assert!(tag.contains("src=\""), "the script tag is external: {tag}");
    let open_end = tag.find('>').expect("the open tag end: {tag}");
    assert!(
        tag[open_end + 1..].is_empty(),
        "no inline script content: {page}"
    );
    assert!(!page.contains("<style"), "no <style: {page}");
    for attribute in ["onclick", "onload", "onerror", "onsubmit", "onfocus"] {
        assert!(
            !page.contains(attribute),
            "no event attribute {attribute}: {page}"
        );
    }
}

#[test]
fn layout_has_htmx_script_and_config_meta_and_no_inline_script() {
    let page = layout("Title", Some(&view()), "rust", body()).into_string();
    let script = format!(
        "<script src=\"/ui/static/htmx.min.js?v={}\" defer>",
        crate::assets::htmx_hash()
    );
    assert!(page.contains(&script), "htmx script tag: {page}");
    assert!(page.contains("htmx-config"), "htmx-config meta: {page}");
    for key in [
        "allowEval",
        "allowScriptTags",
        "includeIndicatorStyles",
        "historyCacheSize",
    ] {
        assert!(page.contains(key), "htmx-config key {key}: {page}");
    }
    assert!(
        page.contains("form class=\"site-search\""),
        "search form: {page}"
    );
    assert!(
        page.contains(r#"name="q""#),
        "the form posts the q parameter: {page}"
    );
    assert!(
        page.contains(r#"value="rust""#),
        "the form preserves the current query: {page}"
    );
}

#[test]
fn layout_shows_logout_form_with_csrf_when_signed_in() {
    let page = layout("Title", Some(&view()), "", body()).into_string();
    assert!(
        page.contains(r#"action="/ui/logout""#),
        "logout form: {page}"
    );
    assert!(page.contains(r#"name="csrf""#), "csrf field: {page}");
    assert!(page.contains(r#"value="tok123""#), "csrf token: {page}");
    assert!(page.contains("alice"), "username: {page}");
    assert!(
        page.contains("hx-boost=\"false\""),
        "the logout form posts without boosted navigation: {page}"
    );
}

#[test]
fn layout_shows_feed_link_only_with_session() {
    let signed = layout("Title", Some(&view()), "", body()).into_string();
    assert!(
        signed.contains(r#"href="/ui/feed""#),
        "the Feed link for signed-in users: {signed}"
    );
    let anonymous = layout("Title", None, "", body()).into_string();
    assert!(
        !anonymous.contains(r#"href="/ui/feed""#),
        "no Feed link for anonymous visitors: {anonymous}"
    );
}

#[test]
fn layout_loads_ui_js_after_htmx_and_boots_body() {
    let page = layout("Title", None, "", body()).into_string();
    let htmx_tag = page
        .find("/ui/static/htmx.min.js?v=")
        .expect("the htmx script: {page}");
    let ui_script = format!(
        "<script src=\"/ui/static/ui.js?v={}\" defer>",
        crate::assets::ui_hash()
    );
    let ui_tag = page
        .find(&ui_script)
        .unwrap_or_else(|| panic!("the ui.js script tag: {page}"));
    assert!(
        ui_tag > htmx_tag,
        "ui.js loads after htmx so htmx:afterSettle is available first"
    );
    assert!(
        page.contains(r#"body hx-boost="true""#),
        "the body enables htmx boosted navigation: {page}"
    );
}

#[test]
fn layout_renders_hidden_preserved_mini_player() {
    let page = layout("Title", None, "", body()).into_string();
    let mini = r#"<div id="mini-player" class="mini-player" hx-preserve="true" hidden></div>"#;
    let at = page
        .find(mini)
        .unwrap_or_else(|| panic!("the hidden preserved mini-player: {page}"));
    let main = page
        .find(r#"main id="content""#)
        .expect("the main element: {page}");
    assert!(at > main, "the mini-player comes after main: {page}");
    let body_end = page.find("</body>").expect("the body end tag: {page}");
    assert!(at < body_end, "the mini-player is inside the body: {page}");
}

/// A fixed theme lands on `<html>` and in the colour-scheme meta; the
/// system theme and guests get neither.
#[test]
fn the_chosen_theme_is_on_the_page() {
    let light = SessionView {
        theme: api::Theme::Light,
        ..view()
    };
    let page = layout("Title", Some(&light), "", body()).into_string();
    assert!(
        page.contains(r#"<html lang="en" data-theme="light">"#),
        "{page}"
    );
    assert!(
        page.contains(r#"<meta name="color-scheme" content="light">"#),
        "{page}"
    );
    for session in [None, Some(&view())] {
        let page = layout("Title", session, "", body()).into_string();
        assert!(page.contains(r#"<html lang="en">"#), "{page}");
        assert!(page.contains(r#"content="dark light""#), "{page}");
    }
}
