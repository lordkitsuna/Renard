//! Unit tests of the server-rendered channel page.

use maud::html;
use model::channel::Channel;
use model::{ContentItem, StreamItem};

use crate::channel::{channel_body, fragment_body, truncate_description, upload_cards};

fn stream_item(title: &str, duration: i64) -> StreamItem {
    StreamItem {
        url: Some(format!("/watch?v={}", title.replace(' ', "-"))),
        title: Some(title.to_string()),
        thumbnail: Some("https://i.ytimg.com/vi/x/hqdefault.jpg".to_string()),
        uploader_name: Some("Test Channel".to_string()),
        uploader_url: Some("/channel/UCaaaaaaaaaaaaaaaaaaaaaa".to_string()),
        uploaded_date: Some("2 years ago".to_string()),
        duration,
        views: 1500,
        ..StreamItem::default()
    }
}

fn test_channel() -> Channel {
    Channel {
        id: Some("UCaaaaaaaaaaaaaaaaaaaaaa".to_string()),
        name: Some("Test Channel".to_string()),
        avatar_url: Some("https://yt3.ggpht.com/avatar".to_string()),
        banner_url: Some("https://yt3.ggpht.com/banner".to_string()),
        description: Some("A <b>test</b> channel description.".to_string()),
        nextpage: Some("page/2&x=1".to_string()),
        subscriber_count: 25000,
        verified: true,
        related_streams: vec![
            ContentItem::Stream(stream_item("First video", 125)),
            ContentItem::Stream(stream_item("Second video", 300)),
        ],
        ..Channel::default()
    }
}

#[test]
fn channel_page_renders_header_and_cards() {
    let channel = test_channel();
    let cards = upload_cards(&channel.related_streams);
    let page = channel_body(
        &channel,
        "UCaaaaaaaaaaaaaaaaaaaaaa",
        &cards,
        channel.nextpage.as_deref(),
        &html! {},
    )
    .into_string();
    assert!(page.contains("class=\"channel-banner\""), "banner: {page}");
    assert!(page.contains("class=\"channel-avatar\""), "avatar: {page}");
    assert!(page.contains("class=\"channel-name\""), "name: {page}");
    assert!(page.contains("Test Channel"), "name text: {page}");
    assert!(
        page.contains("25.0K subscribers"),
        "subscriber count: {page}"
    );
    assert!(
        page.contains("class=\"channel-desc\""),
        "description: {page}"
    );
    assert!(page.contains("class=\"results\""), "uploads grid: {page}");
    assert!(
        page.contains("/ui/watch?v=First-video"),
        "first card watch link: {page}"
    );
    assert!(page.contains("First video"), "first card title: {page}");
    assert!(page.contains("Second video"), "second card title: {page}");
    assert!(page.contains("Load more"), "load-more: {page}");
    assert!(
        page.contains("hx-get=\"/ui/channel/UCaaaaaaaaaaaaaaaaaaaaaa/more?page=page%2F2%26x%3D1\""),
        "load-more URL: {page}"
    );
}

#[test]
fn channel_page_pins_live_first() {
    let mut channel = test_channel();
    channel.related_streams = vec![
        ContentItem::Stream(stream_item("Recorded", 400)),
        ContentItem::Stream(stream_item("Live now", -1)),
        ContentItem::Stream(stream_item("Later", 500)),
    ];
    let cards = upload_cards(&channel.related_streams);
    let page = channel_body(
        &channel,
        "UCaaaaaaaaaaaaaaaaaaaaaa",
        &cards,
        None,
        &html! {},
    )
    .into_string();
    let live_pos = page.find("Live now").expect("live card present: {page}");
    let recorded_pos = page
        .find("Recorded")
        .expect("recorded card present: {page}");
    let later_pos = page.find("Later").expect("later card present: {page}");
    assert!(
        live_pos < recorded_pos && recorded_pos < later_pos,
        "live pinned first, rest in extractor order: {page}"
    );
}

#[test]
fn channel_description_is_escaped_and_truncated() {
    assert_eq!(
        truncate_description("abc"),
        "abc",
        "short descriptions stay"
    );
    let long = format!("{}{}", "x".repeat(700), "TAILMARKER");
    let truncated = truncate_description(&long);
    assert_eq!(truncated.len(), 600, "truncated to the limit");
    assert!(
        !truncated.contains("TAILMARKER"),
        "beyond the limit is dropped"
    );

    let mut channel = test_channel();
    channel.description = Some(format!("<script>alert(1)</script> {}", "y".repeat(650)));
    let page =
        channel_body(&channel, "UCaaaaaaaaaaaaaaaaaaaaaa", &[], None, &html! {}).into_string();
    assert!(
        page.contains("&lt;script&gt;alert(1)&lt;/script&gt;"),
        "escaped description: {page}"
    );
    assert!(!page.contains("<script>alert"), "no live script: {page}");
}

#[test]
fn channel_fragment_has_no_layout_and_next_button() {
    let cards = upload_cards(&[ContentItem::Stream(stream_item("More video", 100))]);
    let fragment = fragment_body("UCaaaaaaaaaaaaaaaaaaaaaa", &cards, Some("tok-2")).into_string();
    assert!(fragment.contains("class=\"results\""), "cards: {fragment}");
    assert!(fragment.contains("Load more"), "next button: {fragment}");
    assert!(
        fragment.contains("hx-swap=\"outerHTML\""),
        "outerHTML swap: {fragment}"
    );
    assert!(!fragment.contains("<html"), "no document: {fragment}");
    assert!(!fragment.contains("<head"), "no head: {fragment}");
    let last = fragment_body("UCaaaaaaaaaaaaaaaaaaaaaa", &cards, None).into_string();
    assert!(
        !last.contains("Load more"),
        "last page has no button: {last}"
    );
}

#[test]
fn channel_page_without_banner_or_description() {
    let mut channel = test_channel();
    channel.avatar_url = None;
    channel.banner_url = None;
    channel.description = Some(String::new());
    channel.subscriber_count = -1;
    channel.verified = false;
    let cards = upload_cards(&channel.related_streams);
    let page = channel_body(
        &channel,
        "UCaaaaaaaaaaaaaaaaaaaaaa",
        &cards,
        None,
        &html! {},
    )
    .into_string();
    assert!(!page.contains("channel-banner"), "no banner: {page}");
    assert!(!page.contains("channel-avatar"), "no avatar: {page}");
    assert!(!page.contains("channel-desc"), "no description: {page}");
    assert!(!page.contains("subscribers"), "no subscriber count: {page}");
    assert!(page.contains("Test Channel"), "name still shown: {page}");
}

#[test]
fn channel_actions_slot_present() {
    let channel = test_channel();
    let cards = upload_cards(&channel.related_streams);
    let page = channel_body(
        &channel,
        "UCaaaaaaaaaaaaaaaaaaaaaa",
        &cards,
        None,
        &html! {},
    )
    .into_string();
    assert!(
        page.contains("class=\"channel-actions\""),
        "empty slot for the subscribe button: {page}"
    );
}
