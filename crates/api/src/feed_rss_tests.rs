//! Unit tests for the feed's Atom variant: escaping, the content filter and
//! the feed document.

use axum::body::to_bytes;
use axum::http::{StatusCode, header};
use model::playlist::Playlist;
use model::search::ContentItem;
use model::streams::StreamItem;

use crate::feed_rss::{apply_filter, atom_feed, escape_xml, rss_playlist_feed};

fn item(title: &str, is_short: bool) -> StreamItem {
    StreamItem {
        title: Some(title.to_owned()),
        is_short,
        ..Default::default()
    }
}

fn titles(items: &[StreamItem]) -> Vec<String> {
    items
        .iter()
        .map(|item| item.title.clone().unwrap_or_default())
        .collect()
}

async fn feed_body(response: axum::http::Response<axum::body::Body>) -> String {
    let bytes = to_bytes(response.into_body(), 1 << 20)
        .await
        .expect("the body reads");
    String::from_utf8(bytes.to_vec()).expect("the body is utf-8")
}

#[test]
fn escape_xml_escapes_all_special_characters() {
    assert_eq!(
        escape_xml("a&b<c>d\"e'f"),
        "a&amp;b&lt;c&gt;d&quot;e&apos;f"
    );
}

#[test]
fn apply_filter_keeps_videos_shorts_or_all() {
    let items = vec![item("video", false), item("short", true)];
    let filtered = |filter: Option<&str>| {
        let kept: Vec<StreamItem> = apply_filter(items.clone(), filter).collect();
        titles(&kept)
    };
    assert_eq!(filtered(Some("videos")), vec!["video".to_owned()]);
    assert_eq!(filtered(Some("shorts")), vec!["short".to_owned()]);
    assert_eq!(
        filtered(Some("everything")),
        vec!["video".to_owned(), "short".to_owned()]
    );
    assert_eq!(filtered(None), vec!["video".to_owned(), "short".to_owned()]);
}

#[tokio::test]
async fn atom_feed_renders_entries_with_escaping() {
    let entry = StreamItem {
        title: Some("Fish & Chips <grill> \"best\" 'ever'".to_owned()),
        url: Some("/watch?v=abc".to_owned()),
        uploaded_date: Some("2026-11-01".to_owned()),
        short_description: Some("a & b".to_owned()),
        ..Default::default()
    };
    let response = atom_feed("Renard feed".to_owned(), vec![entry], "https://example.org");
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response
            .headers()
            .get(header::CONTENT_TYPE)
            .expect("a content type is set")
            .to_str()
            .expect("the content type is utf-8"),
        "application/atom+xml"
    );
    let body = feed_body(response).await;
    assert!(
        body.contains(
            "<title>Fish &amp; Chips &lt;grill&gt; &quot;best&quot; &apos;ever&apos;</title>"
        ),
        "the title is escaped: {body}"
    );
    assert!(body.contains("<entry>"));
    assert!(body.contains("</feed>"));
}

#[tokio::test]
async fn atom_content_is_plain_text_never_html() {
    // A description is an uploader's text: as `type="html"` a feed reader
    // would render the markup it carries after unescaping it.
    let entry = StreamItem {
        title: Some("Episode".to_owned()),
        url: Some("/watch?v=abc".to_owned()),
        short_description: Some("<img src=x onerror=alert(1)>".to_owned()),
        ..Default::default()
    };
    let response = atom_feed("Renard feed".to_owned(), vec![entry], "https://example.org");
    let body = feed_body(response).await;
    assert!(
        body.contains("<content type=\"text\">&lt;img src=x onerror=alert(1)&gt;</content>"),
        "the description is escaped text: {body}"
    );
    assert!(!body.contains("type=\"html\""), "no entry is HTML: {body}");
}

#[tokio::test]
async fn atom_entries_are_updated_at_their_upload_time_in_rfc_3339() {
    let entry = StreamItem {
        title: Some("Episode 1".to_owned()),
        uploaded: 1_700_000_000_000,
        uploaded_date: Some("1 year ago".to_owned()),
        ..Default::default()
    };
    let response = atom_feed("Renard feed".to_owned(), vec![entry], "https://example.org");
    let body = feed_body(response).await;
    assert!(
        body.contains("<updated>2023-11-14T22:13:20Z</updated>"),
        "the upload time is an Atom date: {body}"
    );
    let unknown = StreamItem {
        uploaded: -1,
        uploaded_date: Some("1 year ago".to_owned()),
        ..Default::default()
    };
    let response = atom_feed(
        "Renard feed".to_owned(),
        vec![unknown],
        "https://example.org",
    );
    let body = feed_body(response).await;
    assert!(
        body.contains("<updated>1 year ago</updated>"),
        "an unknown upload time keeps the display date: {body}"
    );
}

#[tokio::test]
async fn atom_feed_with_no_entries_is_a_valid_feed() {
    let response = atom_feed("Renard feed".to_owned(), Vec::new(), "https://example.org");
    let body = feed_body(response).await;
    assert!(body.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>"));
    assert!(body.contains("<title>Renard feed</title>"));
    assert!(!body.contains("<entry>"));
    assert!(body.trim_end().ends_with("</feed>"));
}

#[tokio::test]
async fn atom_feed_links_and_ids_are_absolute() {
    let entry = StreamItem {
        title: Some("Episode 1".to_owned()),
        url: Some("/watch?v=abc123".to_owned()),
        ..Default::default()
    };
    let response = atom_feed("Renard feed".to_owned(), vec![entry], "https://example.org");
    let body = feed_body(response).await;
    assert!(
        body.contains("<link href=\"https://example.org/watch?v=abc123\" />"),
        "the entry link is absolute: {body}"
    );
    assert!(
        body.contains("<id>https://example.org/watch?v=abc123</id>"),
        "the entry id is absolute: {body}"
    );
}

#[tokio::test]
async fn rss_playlist_feed_links_are_absolute() {
    let stream = StreamItem {
        title: Some("Episode 1".to_owned()),
        url: Some("/watch?v=abc123".to_owned()),
        ..Default::default()
    };
    let playlist = Playlist {
        name: Some("Test Playlist".to_owned()),
        uploader: Some("Test Channel".to_owned()),
        related_streams: vec![ContentItem::Stream(stream)],
        ..Default::default()
    };
    let response = rss_playlist_feed(&playlist, "PLtest", "https://example.org");
    let body = feed_body(response).await;
    assert!(
        body.contains("<link>https://example.org/playlist?list=PLtest</link>"),
        "the playlist link is absolute: {body}"
    );
    assert!(
        body.contains("<link>https://example.org/watch?v=abc123</link>"),
        "the item links are absolute: {body}"
    );
}
