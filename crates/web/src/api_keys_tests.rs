//! Unit tests for the settings page rendering: the key list rows, the
//! create form with its CSRF field, the revoke forms, and the
//! create-once result page.

use api::ApiKey;

use crate::api_keys::{CAP_MESSAGE, created_body, date_text, settings_body, settings_page_body};
use time::macros::datetime;

fn key(id: i64, name: &str) -> ApiKey {
    ApiKey {
        id,
        user_id: uuid::Uuid::nil(),
        name: name.to_string(),
        prefix: "rpk_a1b2".to_string(),
        created_at: datetime!(2026-11-23 18:05:00 UTC),
        last_used_at: None,
    }
}

#[test]
fn settings_body_lists_keys_with_forms() {
    let keys = [key(7, "ltsync"), key(9, "proxy box")];
    let page = settings_body(&keys, "csrf-token", None).into_string();
    assert!(page.contains("ltsync"), "the key name is shown: {page}");
    assert!(page.contains("rpk_a1b2"), "the display prefix is shown");
    assert!(page.contains("Last used never"), "an unused key says never");
    assert!(
        page.contains("name=\"csrf\" value=\"csrf-token\""),
        "both forms carry the CSRF token"
    );
    assert!(
        page.contains("name=\"key_id\" value=\"7\""),
        "the revoke form names the key id"
    );
    assert!(
        page.contains("action=\"/ui/settings/api-keys\""),
        "the create form posts to the create route"
    );
    assert!(
        !page.contains("api-keys-empty"),
        "a non-empty list has no empty hint"
    );
}

#[test]
fn settings_body_empty_and_error() {
    let empty = settings_body(&[], "c", None).into_string();
    assert!(empty.contains("no API keys yet"), "the empty hint is shown");
    assert!(!empty.contains("key_id"), "no revoke form without keys");
    let failed = settings_body(&[], "c", Some(CAP_MESSAGE)).into_string();
    assert!(
        failed.contains("form-error"),
        "the error renders as a form error"
    );
    assert!(failed.contains("at most 20"), "the cap message is shown");
}

#[test]
fn created_body_shows_the_key_once_with_a_warning() {
    let page = created_body("ltsync", "rpk_deadbeef").into_string();
    assert!(page.contains("rpk_deadbeef"), "the full key is shown");
    assert!(
        page.contains("shown only once"),
        "the once-warning is shown"
    );
    assert!(page.contains("ltsync"), "the key name is in the heading");
    assert!(
        !page.contains("name=\"csrf\""),
        "the result page needs no form"
    );
}

#[test]
fn date_text_is_utc_minute_precision() {
    assert_eq!(
        date_text(datetime!(2026-11-23 18:05:00 UTC)),
        "2026-11-23 18:05 UTC"
    );
}

#[test]
fn preferences_come_before_the_api_keys() {
    let sections = maud::html! { section class="prefs" { h2 { "Preferences" } } };
    let page = settings_page_body(&[], "c", None, &sections).into_string();
    let heading = page.find("<h1>Settings</h1>").expect("the heading");
    let prefs = page.find("Preferences").expect("the preferences");
    let keys = page.find("API keys").expect("the keys");
    assert!(
        heading < prefs && prefs < keys,
        "heading, preferences, keys: {page}"
    );
}
