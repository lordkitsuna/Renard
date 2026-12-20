//! Unit tests of the server-rendered search page.

use maud::Markup;
use model::{ChannelItem, ContentItem, PlaylistItem, SearchFilter, StreamItem};

use crate::card::ItemKind;
use crate::search::{card_for, fragment_body, parse_filter, search_body, stream_card, truncate_q};

fn stream_item() -> StreamItem {
    StreamItem {
        url: Some("/watch?v=dQw4w9WgXcQ".to_string()),
        title: Some("Rust video".to_string()),
        thumbnail: Some("https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg".to_string()),
        uploader_name: Some("Some Channel".to_string()),
        uploader_url: Some("/channel/UCabc".to_string()),
        uploaded_date: Some("2 years ago".to_string()),
        duration: 125,
        views: 1500,
        ..StreamItem::default()
    }
}

fn channel_item() -> ChannelItem {
    ChannelItem {
        url: "/channel/UCabc".to_string(),
        name: Some("Some Channel".to_string()),
        thumbnail: "https://yt3.ggpht.com/abc".to_string(),
        subscribers: 25000,
        verified: true,
        ..ChannelItem::default()
    }
}

fn playlist_item() -> PlaylistItem {
    PlaylistItem {
        url: "/playlist?list=PL123".to_string(),
        name: Some("My playlist".to_string()),
        thumbnail: "https://i.ytimg.com/vi/abc/hqdefault.jpg".to_string(),
        uploader_name: Some("Some Channel".to_string()),
        videos: 12,
        ..PlaylistItem::default()
    }
}

#[test]
fn search_filter_parsing_defaults_to_videos() {
    assert_eq!(parse_filter(None), SearchFilter::Videos);
    assert_eq!(parse_filter(Some("videos")), SearchFilter::Videos);
    assert_eq!(parse_filter(Some("all")), SearchFilter::All);
    assert_eq!(parse_filter(Some("channels")), SearchFilter::Channels);
    assert_eq!(parse_filter(Some("playlists")), SearchFilter::Playlists);
    assert_eq!(parse_filter(Some("bogus")), SearchFilter::Videos);
    assert_eq!(parse_filter(Some("VIDEOS")), SearchFilter::Videos);
    let long_query = "a".repeat(300);
    assert_eq!(truncate_q(&long_query), "a".repeat(200));
    assert_eq!(truncate_q("abc"), "abc");
}

#[test]
fn search_page_renders_cards_and_load_more() {
    let items = [
        ContentItem::Stream(stream_item()),
        ContentItem::Channel(channel_item()),
        ContentItem::Playlist(playlist_item()),
    ];
    let cards: Vec<Markup> = items.iter().map(card_for).collect();
    let page = search_body(
        "rust lang",
        SearchFilter::Videos,
        &cards,
        Some("page/2&x=1"),
    )
    .into_string();
    assert!(page.contains("class=\"card\""), "video card: {page}");
    assert!(
        page.contains("class=\"card card-channel\""),
        "channel card: {page}"
    );
    assert!(
        page.contains("class=\"card card-playlist\""),
        "playlist card: {page}"
    );
    assert!(
        page.contains("/ui/watch?v=dQw4w9WgXcQ"),
        "watch link: {page}"
    );
    assert!(page.contains("/ui/channel/UCabc"), "channel link: {page}");
    assert!(page.contains("/ui/playlist/PL123"), "playlist link: {page}");
    assert!(page.contains("Load more"), "load-more button: {page}");
    // maud escapes the ampersands of the URL in the attribute; the browser
    // reads them back as `&`.
    assert!(
        page.contains(
            "hx-get=\"/ui/search/more?q=rust%20lang&amp;filter=videos&amp;page=page%2F2%26x%3D1\""
        ),
        "load-more URL: {page}"
    );
    assert!(page.contains("hx-target=\"this\""), "swap target: {page}");
}

#[test]
fn search_page_empty_query_has_no_results() {
    let page = search_body("", SearchFilter::Videos, &[], None).into_string();
    assert!(page.contains("search-hint"), "hint shown: {page}");
    assert!(!page.contains("class=\"card\""), "no cards: {page}");
    assert!(!page.contains("Load more"), "no load-more: {page}");
    let empty = search_body("nothing", SearchFilter::Videos, &[], None).into_string();
    assert!(empty.contains("No results"), "no-results line: {empty}");
}

#[test]
fn search_fragment_has_no_layout_and_next_button() {
    let cards = vec![card_for(&ContentItem::Stream(stream_item()))];
    let fragment = fragment_body("rust", SearchFilter::Videos, &cards, Some("tok2")).into_string();
    assert!(fragment.contains("class=\"card\""), "cards: {fragment}");
    assert!(fragment.contains("Load more"), "next button: {fragment}");
    assert!(
        fragment.contains("hx-swap=\"outerHTML\""),
        "outerHTML swap: {fragment}"
    );
    assert!(!fragment.contains("<html"), "no document: {fragment}");
    assert!(!fragment.contains("<head"), "no head: {fragment}");
    assert!(
        !fragment.contains("site-header"),
        "no site header: {fragment}"
    );
    let last = fragment_body("rust", SearchFilter::Videos, &cards, None).into_string();
    assert!(
        !last.contains("Load more"),
        "last page has no button: {last}"
    );
}

#[test]
fn search_results_escape_html() {
    let mut item = stream_item();
    item.title = Some("<script>alert(1)</script>".to_string());
    let page = search_body(
        "x",
        SearchFilter::Videos,
        &[card_for(&ContentItem::Stream(item))],
        None,
    )
    .into_string();
    assert!(
        page.contains("&lt;script&gt;alert(1)&lt;/script&gt;"),
        "escaped title: {page}"
    );
    assert!(!page.contains("<script>alert"), "no live script: {page}");
    let mut channel = channel_item();
    channel.name = Some("<img src=x onerror=alert(1)>".to_string());
    let page = search_body(
        "x",
        SearchFilter::Channels,
        &[card_for(&ContentItem::Channel(channel))],
        None,
    )
    .into_string();
    assert!(
        page.contains("&lt;img src=x onerror=alert(1)&gt;"),
        "escaped channel name: {page}"
    );
    assert!(!page.contains("<img src=x"), "no live img tag: {page}");
}

/// A live stream item gets the LIVE badge; an unknown duration alone does
/// not make an item live.
#[test]
fn live_stream_items_get_the_live_kind() {
    let live = StreamItem {
        is_live: true,
        duration: -1,
        ..stream_item()
    };
    assert_eq!(stream_card(&live).kind, ItemKind::Live);
    let unknown = StreamItem {
        duration: -1,
        ..stream_item()
    };
    assert_eq!(stream_card(&unknown).kind, ItemKind::Video);
    assert_eq!(stream_card(&stream_item()).kind, ItemKind::Video);
}

#[test]
fn results_offer_the_result_type_pills_with_the_current_one_marked() {
    let cards: Vec<Markup> = vec![card_for(&ContentItem::Stream(StreamItem {
        url: Some("/watch?v=dQw4w9WgXcQ".to_string()),
        title: Some("A video".to_string()),
        ..StreamItem::default()
    }))];
    let body = search_body("lofi beats", SearchFilter::Channels, &cards, None).into_string();
    for filter in ["videos", "channels", "playlists", "all"] {
        assert!(
            body.contains(&format!("/ui/search?q=lofi%20beats&amp;filter={filter}")),
            "a pill for {filter}: {body}"
        );
    }
    assert!(
        body.contains(r#"<a class="active" href="/ui/search?q=lofi%20beats&amp;filter=channels" aria-current="page">Channels</a>"#),
        "the current type is marked: {body}"
    );
    let none = search_body("zzz", SearchFilter::Videos, &[], None).into_string();
    assert!(
        none.contains("filter=channels"),
        "no results still lets you switch type: {none}"
    );
    let empty = search_body("", SearchFilter::Videos, &[], None).into_string();
    assert!(
        !empty.contains("search-filters"),
        "no pills before a query: {empty}"
    );
}
