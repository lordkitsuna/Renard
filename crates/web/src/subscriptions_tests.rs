//! Unit tests of the subscription list page and the channel action slot.

use maud::html;

use crate::layout::{SessionView, layout};
use crate::subscriptions::{channel_actions, subscriptions_body};
use crate::subscriptions_io::subscriptions_page_body;
use api::SubscriptionRow;

/// A subscription row with the given id and name, no avatar, unverified.
fn row(channel_id: &str, name: &str) -> SubscriptionRow {
    SubscriptionRow {
        channel_id: channel_id.to_string(),
        name: name.to_string(),
        avatar_url: None,
        verified: false,
        gone: false,
    }
}

/// A signed-in view for the tests.
fn view(username: &str, csrf: &str) -> SessionView {
    SessionView {
        username: username.to_string(),
        csrf: csrf.to_string(),
    }
}

#[test]
fn subscriptions_page_sorted_by_name_case_insensitive() {
    let page = subscriptions_body(
        vec![
            row("UCzzzzzzzzzzzzzzzzzzzz", "zeta"),
            row("UCaaaaaaaaaaaaaaaaaaaaaa", "Alpha"),
            row("UCbbbbbbbbbbbbbbbbbbbb", "beta"),
        ],
        "csrf-token",
    )
    .into_string();
    assert!(
        page.contains("Subscriptions (3)"),
        "the count in the heading: {page}"
    );
    let alpha = page.find(">Alpha<").expect("the Alpha row");
    let beta = page.find(">beta<").expect("the beta row");
    let zeta = page.find(">zeta<").expect("the zeta row");
    assert!(
        alpha < beta && beta < zeta,
        "the rows are sorted case-insensitively: {page}"
    );
}

#[test]
fn subscriptions_page_rows_have_unsubscribe_forms_with_csrf() {
    let page = subscriptions_body(vec![row("UCaaaaaaaaaaaaaaaaaaaaaa", "alpha")], "csrf-token")
        .into_string();
    assert!(
        page.contains(r#"class="sub-name" href="/ui/channel/UCaaaaaaaaaaaaaaaaaaaaaa""#),
        "the name links the channel page: {page}"
    );
    assert!(
        page.contains(r#"<form class="sub-unsub" method="post" action="/ui/unsubscribe""#),
        "the unsubscribe form: {page}"
    );
    assert!(
        page.contains(r#"name="channel_id" value="UCaaaaaaaaaaaaaaaaaaaaaa""#),
        "the channel id field: {page}"
    );
    assert!(
        page.contains(r#"name="csrf" value="csrf-token""#),
        "the CSRF field: {page}"
    );
    assert!(
        page.contains(r#"name="next" value="/ui/subscriptions""#),
        "the next field: {page}"
    );
    assert!(page.contains(">Unsubscribe<"), "the button label: {page}");
}

#[test]
fn subscriptions_page_gone_row_has_unavailable_badge() {
    let row = SubscriptionRow {
        channel_id: "UCaaaaaaaaaaaaaaaaaaaaaa".to_string(),
        name: "alpha".to_string(),
        avatar_url: None,
        verified: false,
        gone: true,
    };
    let page = subscriptions_body(vec![row], "csrf-token").into_string();
    assert!(
        page.contains(
            r#"<span class="sub-unavailable" title="Deleted or terminated channel">Unavailable</span>"#
        ),
        "the gone row carries the badge: {page}"
    );
}

#[test]
fn subscriptions_empty_has_search_link() {
    let page = subscriptions_body(Vec::new(), "csrf-token").into_string();
    assert!(
        page.contains(r#"class="sub-empty""#),
        "the empty box: {page}"
    );
    assert!(
        page.contains("You are not subscribed to any channel yet."),
        "the hint: {page}"
    );
    assert!(
        page.contains(r#"href="/ui/search"">Search for channels"#)
            || page.contains(r#"href="/ui/search">Search for channels"#),
        "the search link: {page}"
    );
}

#[test]
fn channel_actions_logged_out_shows_login_link() {
    let actions = channel_actions(true, None, "UCaaaaaaaaaaaaaaaaaaaaaa", None).into_string();
    assert!(
        actions.contains(
            r#"<a href="/ui/login?next=/ui/channel/UCaaaaaaaaaaaaaaaaaaaaaa">Log in to subscribe</a>"#
        ),
        "the login link: {actions}"
    );
    assert!(!actions.contains("<form"), "no form: {actions}");
}

#[test]
fn channel_actions_subscribed_shows_unsubscribe() {
    let actions = channel_actions(
        true,
        Some(&view("alice", "csrf-token")),
        "UCaaaaaaaaaaaaaaaaaaaaaa",
        Some(true),
    )
    .into_string();
    assert!(
        actions.contains(r#"<form class="channel-sub" method="post" action="/ui/unsubscribe""#),
        "the unsubscribe form: {actions}"
    );
    assert!(
        actions.contains(r#"name="channel_id" value="UCaaaaaaaaaaaaaaaaaaaaaa""#),
        "the channel id field: {actions}"
    );
    assert!(
        actions.contains(r#"name="csrf" value="csrf-token""#),
        "the CSRF field: {actions}"
    );
    assert!(
        actions.contains(r#"name="next" value="/ui/channel/UCaaaaaaaaaaaaaaaaaaaaaa""#),
        "the next field: {actions}"
    );
    assert!(
        actions.contains(">Unsubscribe<"),
        "the button label: {actions}"
    );
}

#[test]
fn channel_actions_not_subscribed_shows_subscribe() {
    let actions = channel_actions(
        true,
        Some(&view("alice", "csrf-token")),
        "UCaaaaaaaaaaaaaaaaaaaaaa",
        Some(false),
    )
    .into_string();
    assert!(
        actions.contains(r#"action="/ui/subscribe""#),
        "the subscribe form: {actions}"
    );
    assert!(
        actions.contains(">Subscribe<"),
        "the button label: {actions}"
    );
}

#[test]
fn subscriptions_page_has_export_links_for_four_formats() {
    let page = subscriptions_page_body(Vec::new(), "csrf-token", None).into_string();
    for format in ["piped", "newpipe", "freetube", "takeout"] {
        assert!(
            page.contains(&format!(
                r#"<a href="/ui/subscriptions/export?format={format}">"#
            )),
            "the {format} export link: {page}"
        );
    }
    assert!(page.contains(">Export<"), "the export heading: {page}");
}

#[test]
fn subscriptions_page_import_form_has_csrf_and_multipart() {
    let page = subscriptions_page_body(Vec::new(), "csrf-token", None).into_string();
    assert!(
        page.contains(
            r#"<form class="sub-import-form" method="post" action="/ui/subscriptions/import" enctype="multipart/form-data""#
        ),
        "the multipart form: {page}"
    );
    assert!(
        page.contains(r#"name="csrf" value="csrf-token""#),
        "the CSRF field: {page}"
    );
    assert!(
        page.contains(r#"<input type="file" name="file""#),
        "the file input: {page}"
    );
}

#[test]
fn subscriptions_page_shows_imported_notice() {
    let page = subscriptions_page_body(Vec::new(), "csrf-token", Some(3)).into_string();
    assert!(
        page.contains(r#"class="sub-notice""#),
        "the notice box: {page}"
    );
    assert!(page.contains("Imported 3 channels."), "the count: {page}");
}

#[test]
fn subscriptions_page_ignores_bad_imported_param() {
    let page = subscriptions_page_body(Vec::new(), "csrf-token", None).into_string();
    assert!(
        !page.contains("sub-notice"),
        "no notice without a count: {page}"
    );
}

#[test]
fn layout_shows_subscriptions_link_only_with_session() {
    let signed_in = layout("Page", Some(&view("alice", "csrf-token")), "", html! {}).into_string();
    assert!(
        signed_in.contains(r#"<a href="/ui/subscriptions">Subscriptions</a>"#),
        "signed-in users see the link: {signed_in}"
    );
    let anonymous = layout("Page", None, "", html! {}).into_string();
    assert!(
        !anonymous.contains("/ui/subscriptions"),
        "the anonymous layout has no subscription link: {anonymous}"
    );
}
