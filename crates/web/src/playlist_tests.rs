//! The unit tests of the server-rendered playlist page.

use crate::playlist::{fragment_body, playlist_body, playlist_cards};
use model::StreamItem;
use model::playlist::Playlist;
use model::search::ContentItem;

const ID: &str = "PL123";

fn stream(title: &str, duration: i64) -> StreamItem {
    StreamItem {
        url: Some(format!("/watch?v={}", title.replace(' ', "-"))),
        title: Some(title.to_string()),
        thumbnail: Some("https://i.ytimg.com/vi/x/hqdefault.jpg".to_string()),
        duration,
        ..StreamItem::default()
    }
}

fn playlist() -> Playlist {
    Playlist {
        name: Some("Test playlist".to_string()),
        thumbnail_url: Some("https://i.ytimg.com/vi/x/hqdefault.jpg".to_string()),
        description: None,
        nextpage: Some("tok-2".to_string()),
        uploader: Some("Test Channel".to_string()),
        uploader_url: Some("/channel/UCaaaaaaaaaaaaaaaaaaaaaa".to_string()),
        uploader_avatar: None,
        banner_url: None,
        videos: 3,
        related_streams: vec![
            ContentItem::Stream(stream("First video", 125)),
            ContentItem::Stream(stream("Second video", 300)),
        ],
    }
}

#[test]
fn playlist_page_renders_header_and_cards() {
    let playlist = playlist();
    let cards = playlist_cards(&playlist.related_streams, ID);
    let body =
        playlist_body(&playlist, ID, &cards, playlist.nextpage.as_deref(), None).into_string();
    assert!(
        body.contains(r#"<h1 class="playlist-title">Test playlist</h1>"#),
        "the name is the page title: {body}"
    );
    assert!(
        body.contains(r#"class="playlist-thumbnail" src="https://i.ytimg.com/vi/x/hqdefault.jpg""#),
        "the thumbnail image: {body}"
    );
    assert!(
        body.contains(r#"<a class="playlist-uploader" href="/ui/channel/UCaaaaaaaaaaaaaaaaaaaaaa">Test Channel</a>"#),
        "the uploader links to their channel: {body}"
    );
    assert!(body.contains("3 videos"), "the video count: {body}");
    assert!(
        body.contains(&format!("/ui/watch?v=First-video&amp;list={ID}")),
        "the first card links to the watch page with the list: {body}"
    );
    assert!(body.contains("Load more"), "the load-more control: {body}");
}

#[test]
fn playlist_cards_link_watch_with_list_param() {
    let items = vec![ContentItem::Stream(stream("Only video", 10))];
    let card = playlist_cards(&items, "PL a+b")[0].clone().into_string();
    assert!(
        card.contains("/ui/watch?v=Only-video&amp;list=PL%20a%2Bb"),
        "the list parameter is percent-encoded: {card}"
    );
}

#[test]
fn playlist_description_is_escaped_and_truncated() {
    let mut playlist = playlist();
    playlist.description = Some(format!("<b>evil</b> {}", "x".repeat(700)));
    let cards = playlist_cards(&playlist.related_streams, ID);
    let body = playlist_body(&playlist, ID, &cards, None, None).into_string();
    assert!(
        body.contains("&lt;b&gt;evil&lt;/b&gt;"),
        "the description is escaped: {body}"
    );
    assert!(
        !body.contains("<b>evil</b>"),
        "no raw html in the description: {body}"
    );
    assert!(
        body.contains(&"x".repeat(580)),
        "most of the description survives the truncation: {body}"
    );
    assert!(
        !body.contains(&"x".repeat(601)),
        "the description is truncated to 600 chars: {body}"
    );
}

#[test]
fn playlist_fragment_has_no_layout_and_next_button() {
    let cards = playlist_cards(&playlist().related_streams, ID);
    let body = fragment_body(ID, &cards, Some("tok-2")).into_string();
    assert!(
        !body.contains("<html"),
        "the fragment has no layout shell: {body}"
    );
    assert!(
        body.contains(r#"class="results""#),
        "the fragment wraps the cards: {body}"
    );
    assert!(
        body.contains(&format!("/ui/playlist/{ID}/more?page=tok-2")),
        "the fragment carries the next load-more control: {body}"
    );
    let body = fragment_body(ID, &[], None).into_string();
    assert!(
        !body.contains("Load more"),
        "no further control without a token: {body}"
    );
}

#[test]
fn playlist_page_without_optional_fields() {
    let playlist = Playlist::default();
    let cards = playlist_cards(&playlist.related_streams, "PLx");
    let body = playlist_body(&playlist, "PLx", &cards, None, None).into_string();
    assert!(
        body.contains(r#"<h1 class="playlist-title">PLx</h1>"#),
        "the id is the fallback title: {body}"
    );
    assert!(
        !body.contains("playlist-thumbnail"),
        "no thumbnail without a URL: {body}"
    );
    assert!(!body.contains("videos"), "no video count at zero: {body}");
    assert!(
        body.contains(r#"class="results""#),
        "the results container is still rendered: {body}"
    );
}

#[test]
fn playlist_actions_slot_present() {
    let playlist = playlist();
    let cards = playlist_cards(&playlist.related_streams, ID);
    let body = playlist_body(&playlist, ID, &cards, None, None).into_string();
    assert!(
        body.contains(r#"<div class="playlist-actions"></div>"#),
        "the empty actions slot is rendered: {body}"
    );
}

#[test]
fn play_all_starts_the_first_video_in_the_playlist() {
    let playlist = playlist();
    let cards = playlist_cards(&playlist.related_streams, ID);
    let body = playlist_body(&playlist, ID, &cards, None, None).into_string();
    let first = match playlist.related_streams.first() {
        Some(ContentItem::Stream(stream)) => stream
            .url
            .as_deref()
            .and_then(|url| url.strip_prefix("/watch?v="))
            .map(str::to_owned),
        _ => None,
    }
    .expect("the fixture starts with a stream");
    assert!(
        body.contains(&format!(r#"href="/ui/watch?v={first}&amp;list={ID}""#))
            && body.contains("Play all"),
        "Play all links the first video with the list: {body}"
    );
}
