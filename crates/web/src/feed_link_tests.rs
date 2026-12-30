use super::*;

#[test]
fn without_a_link_the_section_offers_to_make_one() {
    let html = section_body(None, false, "tok", &FeedPanel::Plain).into_string();
    assert!(html.contains(r#"id="feed-rss""#), "{html}");
    assert!(
        html.contains(r#"action="/ui/settings/feed-token""#),
        "{html}"
    );
    assert!(html.contains("Make an RSS link"), "{html}");
    assert!(!html.contains("/remove"), "nothing to turn off: {html}");
}

#[test]
fn an_existing_link_shows_its_date_but_never_a_url() {
    let created = time::macros::datetime!(2026-12-30 09:15 UTC);
    let html = section_body(Some(created), false, "tok", &FeedPanel::Plain).into_string();
    assert!(html.contains("made 2026-12-30 09:15 UTC"), "{html}");
    assert!(html.contains("the old one stops working"), "{html}");
    assert!(
        html.contains(r#"action="/ui/settings/feed-token/remove""#),
        "{html}"
    );
    assert!(
        !html.contains("/feed/rss"),
        "the link is never shown again: {html}"
    );
}

#[test]
fn a_new_link_is_shown_once_with_the_feed_token() {
    let url = "https://example.org/feed/rss?authToken=rft_abc".to_owned();
    let created = time::macros::datetime!(2026-12-30 09:15 UTC);
    let html = section_body(Some(created), false, "tok", &FeedPanel::Created(url)).into_string();
    assert!(
        html.contains("https://example.org/feed/rss?authToken=rft_abc"),
        "{html}"
    );
    assert!(html.contains("shown only once"), "{html}");
}

#[test]
fn an_unreadable_status_says_so() {
    let html = section_body(None, true, "tok", &FeedPanel::Plain).into_string();
    assert!(html.contains("cannot be read"), "{html}");
}
