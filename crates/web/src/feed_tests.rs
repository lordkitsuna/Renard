//! Unit tests of the feed ordering and the page and fragment rendering.

use model::StreamItem;

use crate::card::{ItemKind, stream_kind};
use crate::feed::{feed_body, feed_fragment, group_by_channel, live_strip, order_feed};
use crate::feed_filter::FeedFilters;

fn item(title: &str, duration: i64, uploaded: i64) -> StreamItem {
    StreamItem {
        title: Some(title.to_string()),
        duration,
        uploaded,
        ..Default::default()
    }
}

fn channel_item(title: &str, id: &str, name: &str, duration: i64, uploaded: i64) -> StreamItem {
    StreamItem {
        title: Some(title.to_string()),
        duration,
        uploaded,
        uploader_name: Some(name.to_string()),
        uploader_url: Some(format!("/channel/{id}")),
        ..Default::default()
    }
}

#[test]
fn order_feed_pins_live_first_then_newest() {
    let first_live = item("live-a", -1, -1);
    let second_live = item("live-b", -1, -1);
    let newest = item("new", 300, 3_000);
    let oldest = item("old", 300, 1_000);
    let ordered = order_feed(vec![newest, first_live, oldest, second_live]);
    let titles: Vec<&str> = ordered
        .iter()
        .map(|i| {
            i.title
                .as_ref()
                .expect("every test item has a title")
                .as_str()
        })
        .collect();
    assert_eq!(
        titles,
        vec!["live-a", "live-b", "new", "old"],
        "the live streams keep the core order first, then the known uploads newest-first"
    );
}

#[test]
fn order_feed_unknown_dates_last_and_stable() {
    let unknown_a = item("unknown-a", 300, -1);
    let known = item("known", 300, 2_000);
    let unknown_b = item("unknown-b", 300, -1);
    let ordered = order_feed(vec![unknown_a, known, unknown_b]);
    let titles: Vec<&str> = ordered
        .iter()
        .map(|i| {
            i.title
                .as_ref()
                .expect("every test item has a title")
                .as_str()
        })
        .collect();
    assert_eq!(
        titles,
        vec!["known", "unknown-a", "unknown-b"],
        "the known uploads first, the unknown dates last in input order"
    );
}

#[test]
fn group_by_channel_orders_groups_by_newest_item() {
    let a_new = channel_item("a-new", "UCa", "Chan A", 300, 2_000);
    let b_new = channel_item("b-new", "UCb", "Chan B", 300, 3_000);
    let b_old = channel_item("b-old", "UCb", "Chan B", 300, 1_000);
    let a_old = channel_item("a-old", "UCa", "Chan A", 300, 1_500);
    let b_live = channel_item("b-live", "UCb", "Chan B", -1, -1);
    let orphan = StreamItem {
        title: Some("orphan".to_string()),
        uploader_url: Some("https://www.youtube.com/user/nichannel".to_string()),
        ..Default::default()
    };
    let groups = group_by_channel(&[a_new, b_new, b_old, a_old, b_live, orphan]);
    assert_eq!(groups.len(), 2, "one group per resolvable channel");
    assert_eq!(groups[0].channel_name, "Chan B", "the newest group first");
    assert_eq!(groups[1].channel_name, "Chan A", "the second group after");
    assert_eq!(
        groups[0].channel_url, "/ui/channel/UCb",
        "the heading links the channel page"
    );
    assert_eq!(groups[0].cards.len(), 3, "all of the first group's items");
    assert_eq!(groups[1].cards.len(), 2, "all of the second group's items");
}

#[test]
fn feed_page_renders_cards_and_load_more() {
    let items: Vec<StreamItem> = (0..65)
        .map(|i| item(&format!("v{i:02}"), 300, 1_000_000 - i as i64))
        .collect();
    let page = feed_body(items, false, &FeedFilters::default(), false).into_string();
    assert!(page.contains("v00"), "the newest card: {page}");
    assert!(
        !page.contains("v60"),
        "the item beyond the first page is not rendered: {page}"
    );
    assert!(
        page.contains(r#"hx-get="/ui/feed/more?offset=60""#),
        "the load-more control of the next page: {page}"
    );
    assert!(page.contains("Newest first"), "the toggle pair: {page}");
    assert!(page.contains("Group by channel"), "the toggle pair: {page}");
}

#[test]
fn feed_fragment_has_no_layout_and_next_control() {
    let items: Vec<StreamItem> = (0..65)
        .map(|i| item(&format!("v{i:02}"), 300, 1_000_000 - i as i64))
        .collect();
    let fragment = feed_fragment(&items, 60, &FeedFilters::default()).into_string();
    assert!(
        !fragment.to_lowercase().starts_with("<!doctype"),
        "the fragment has no layout shell: {fragment}"
    );
    assert!(
        fragment.contains("v60"),
        "the first item of the requested page: {fragment}"
    );
    assert!(
        !fragment.contains("v00"),
        "no item of the first page: {fragment}"
    );
    assert!(
        !fragment.contains("hx-get"),
        "no next control at the end: {fragment}"
    );
    let first = feed_fragment(&items, 0, &FeedFilters::default()).into_string();
    assert!(first.contains("v00"), "the first item: {first}");
    assert!(
        first.contains(r#"hx-get="/ui/feed/more?offset=60""#),
        "the next control: {first}"
    );
    let past = feed_fragment(&items, 120, &FeedFilters::default()).into_string();
    assert!(
        !past.contains("hx-get"),
        "a past-the-end offset renders nothing: {past}"
    );
}

#[test]
fn feed_item_unknown_duration_is_not_live() {
    assert_eq!(
        stream_kind(false, -1),
        ItemKind::Video,
        "an unknown duration alone is not live evidence"
    );
    assert_eq!(
        stream_kind(false, 300),
        ItemKind::Video,
        "a known duration is not live evidence either"
    );
}

#[test]
fn feed_item_live_flag_is_live() {
    assert_eq!(
        stream_kind(true, -1),
        ItemKind::Live,
        "positive live evidence marks the item live"
    );
}

#[test]
fn feed_empty_has_search_link() {
    let page = feed_body(Vec::new(), false, &FeedFilters::default(), false).into_string();
    assert!(
        page.contains(r#"href="/ui/search""#),
        "the search link: {page}"
    );
    assert!(
        page.contains("not subscribed"),
        "the friendly empty text: {page}"
    );
}

fn live_row(login: &str, title: &str, viewers: i64) -> api::TwitchLiveRow {
    api::TwitchLiveRow {
        channel_id: "100000001".to_string(),
        login: login.to_string(),
        name: login.to_string(),
        title: title.to_string(),
        viewers,
        started_ms: 1_000,
        avatar_url: None,
        game: None,
    }
}

#[test]
fn live_strip_hidden_when_nothing_live() {
    assert_eq!(
        live_strip(&[], &[]).into_string(),
        "",
        "no live channels means no markup at all"
    );
}

#[test]
fn live_strip_lists_login_title_and_viewers() {
    let strip = live_strip(&[live_row("onair", "Building things", 42)], &[]).into_string();
    assert!(strip.contains(r#"class="live-now""#), "{strip}");
    assert!(strip.contains("Live now"), "{strip}");
    assert!(
        strip.contains(r#"href="/ui/tw/onair""#),
        "each entry links to its watch page: {strip}"
    );
    assert!(strip.contains("onair"), "{strip}");
    assert!(strip.contains("Building things"), "{strip}");
    assert!(strip.contains("42 viewers"), "{strip}");
}

/// YouTube channels live now join the strip, linking to the stream's watch
/// page (lib-6's `youtube_live`).
#[test]
fn live_strip_lists_youtube_streams() {
    let row = api::YoutubeLiveRow {
        channel_id: "UCabc".to_string(),
        video_id: "dQw4w9WgXcQ".to_string(),
        title: Some("Late show".to_string()),
        viewers: Some(1200),
        thumbnail_url: None,
        started_ms: 1_000,
        name: Some("A Channel".to_string()),
        avatar_url: None,
    };
    let strip = live_strip(&[], &[row]).into_string();
    assert!(strip.contains(r#"href="/watch?v=dQw4w9WgXcQ""#), "{strip}");
    assert!(strip.contains("A Channel"), "{strip}");
    assert!(strip.contains("Late show"), "{strip}");
    assert!(strip.contains("1200 watching"), "{strip}");
}

/// twitch-feed-1: a Twitch broadcast card links to its VOD or channel
/// page, shows its length and age, and a live one its viewers.
#[test]
fn twitch_cards_link_to_twitch_pages() {
    use crate::feed::feed_card;
    let vod = StreamItem {
        url: Some("/ui/tw/v/2611".to_owned()),
        title: Some("Speedrun".to_owned()),
        uploader_name: Some("Chan".to_owned()),
        uploader_url: Some("/ui/tw/chan".to_owned()),
        duration: 3_600,
        views: 9,
        uploaded: 1_700_000_000_000,
        ..StreamItem::default()
    };
    let card = feed_card(&vod);
    assert_eq!(card.url, "/ui/tw/v/2611");
    assert_eq!(card.channel_url.as_deref(), Some("/ui/tw/chan"));
    assert_eq!(card.duration_secs, Some(3_600));
    assert!(card.published_text.is_some(), "the age is shown");

    let live = StreamItem {
        url: Some("/ui/tw/chan".to_owned()),
        is_live: true,
        duration: -1,
        views: 120,
        ..vod.clone()
    };
    let card = feed_card(&live);
    assert_eq!(card.kind, ItemKind::Live);
    assert_eq!(card.live_viewers, Some(120));
    assert_eq!(card.views, None);

    let ended = StreamItem {
        url: Some("/ui/tw/chan".to_owned()),
        duration: 0,
        ..vod
    };
    assert_eq!(
        feed_card(&ended).duration_secs,
        None,
        "an unknown length shows none"
    );
}

/// The grouped view keeps a Twitch channel's broadcasts together, its
/// heading linking to the channel page.
#[test]
fn grouping_puts_twitch_channels_in_their_own_groups() {
    let mut youtube = item("yt", 60, 2_000);
    youtube.uploader_url = Some("/channel/UCabc".to_owned());
    youtube.uploader_name = Some("Tube".to_owned());
    let mut twitch = item("tw", 60, 3_000);
    twitch.url = Some("/ui/tw/v/1".to_owned());
    twitch.uploader_url = Some("/ui/tw/chan".to_owned());
    twitch.uploader_name = Some("Chan".to_owned());
    let groups = group_by_channel(&[youtube, twitch.clone(), twitch]);
    let headings: Vec<(&str, &str, usize)> = groups
        .iter()
        .map(|group| {
            (
                group.channel_name.as_str(),
                group.channel_url.as_str(),
                group.cards.len(),
            )
        })
        .collect();
    assert_eq!(
        headings,
        vec![("Chan", "/ui/tw/chan", 2), ("Tube", "/ui/channel/UCabc", 1)]
    );
}
