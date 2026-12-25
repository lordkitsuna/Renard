//! Unit tests of the item card.

use crate::card::{CardItem, ItemKind, image_src, item_card, safe_href};

fn base() -> CardItem {
    CardItem {
        kind: ItemKind::Video,
        title: "A video".to_string(),
        url: "/video/abc".to_string(),
        thumbnail: None,
        channel_name: None,
        channel_url: None,
        duration_secs: None,
        views: None,
        published_text: None,
        live_viewers: None,
    }
}

fn render(item: &CardItem) -> String {
    item_card(item).into_string()
}

#[test]
fn card_escapes_html_in_title_and_channel() {
    let mut item = base();
    item.title = "<script>alert(1)</script>".to_string();
    item.channel_name = Some("Bob & \"Sons\"".to_string());
    item.channel_url = Some("/channel/x".to_string());
    let page = render(&item);
    assert!(page.contains("&lt;script&gt;"), "escaped: {page}");
    assert!(!page.contains("<script"), "no script: {page}");
    assert!(page.contains("&amp;"), "escaped channel: {page}");
}

#[test]
fn card_live_has_live_badge_and_viewers() {
    let mut item = base();
    item.kind = ItemKind::Live;
    item.live_viewers = Some(42);
    let page = render(&item);
    assert!(page.contains("LIVE"), "live badge: {page}");
    assert!(page.contains("42"), "viewers: {page}");
}

#[test]
fn card_vod_has_vod_badge() {
    let mut item = base();
    item.kind = ItemKind::Vod;
    let page = render(&item);
    assert!(page.contains("VOD"), "vod badge: {page}");
}

#[test]
fn card_video_has_duration_badge() {
    let mut item = base();
    item.duration_secs = Some(3725);
    let page = render(&item);
    assert!(page.contains("1:02:05"), "duration badge: {page}");
}

#[test]
fn card_thumbnail_is_lazy_with_dimensions() {
    let mut item = base();
    item.thumbnail = Some("https://img.example.com/t.jpg".to_string());
    let page = render(&item);
    assert!(page.contains(r#"loading="lazy""#), "lazy: {page}");
    assert!(page.contains(r#"width="640""#), "width: {page}");
    assert!(page.contains(r#"height="360""#), "height: {page}");
    assert!(
        page.contains("https://img.example.com/t.jpg"),
        "src: {page}"
    );
}

#[test]
fn safe_href_accepts_slash_and_https_only() {
    assert_eq!(safe_href("/video/abc"), Some("/video/abc"));
    assert_eq!(
        safe_href("https://example.com/v"),
        Some("https://example.com/v")
    );
}

#[test]
fn safe_href_rejects_javascript_and_data_schemes() {
    assert_eq!(safe_href("javascript:alert(1)"), None);
    assert_eq!(safe_href("data:text/html,xx"), None);
}

#[test]
fn safe_href_rejects_protocol_relative() {
    assert_eq!(safe_href("//example.com"), None);
    assert_eq!(safe_href("//example.com/v"), None);
    assert_eq!(safe_href("/\\/example.com"), None);
    // A single leading slash not followed by `/` or `\` is still allowed.
    assert_eq!(safe_href("/video/abc"), Some("/video/abc"));
    assert_eq!(safe_href("/"), Some("/"));
}

#[test]
fn an_image_without_a_scheme_is_https() {
    assert_eq!(
        image_src("//yt3.ggpht.com/abc=s176").as_deref(),
        Some("https://yt3.ggpht.com/abc=s176"),
        "outside a request nothing is proxied"
    );
    assert_eq!(image_src("http://example.com/x.jpg"), None);
}
