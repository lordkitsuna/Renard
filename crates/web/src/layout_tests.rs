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
    }
}

#[test]
fn layout_has_doctype_lang_viewport_and_stylesheet_link() {
    let page = layout("Title", None, body()).into_string();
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
    let page = layout("Title", Some(&view()), body()).into_string();
    assert!(!page.contains("<script"), "no <script: {page}");
    assert!(!page.contains("<style"), "no <style: {page}");
    for attribute in ["onclick", "onload", "onerror", "onsubmit", "onfocus"] {
        assert!(
            !page.contains(attribute),
            "no event attribute {attribute}: {page}"
        );
    }
}

#[test]
fn layout_shows_logout_form_with_csrf_when_signed_in() {
    let page = layout("Title", Some(&view()), body()).into_string();
    assert!(
        page.contains(r#"action="/ui/logout""#),
        "logout form: {page}"
    );
    assert!(page.contains(r#"name="csrf""#), "csrf field: {page}");
    assert!(page.contains(r#"value="tok123""#), "csrf token: {page}");
    assert!(page.contains("alice"), "username: {page}");
}
