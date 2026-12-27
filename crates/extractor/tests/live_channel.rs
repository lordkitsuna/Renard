//! End-to-end channel tests against YouTube (network access required).
//!
//! Run with `cargo test -p extractor -- --ignored`.

use std::path::Path;

use extractor::Extractor;
use extractor::RustyPipeExtractor;
use model::channel::Channel;
use model::search::ContentItem;

const RICK_ASTLEY: &str = "UCuAXFkgsw1L7xaCfnd5JJOw";
/// Google for Developers: a channel with a large public playlist list.
const GOOGLE_DEVS: &str = "UC_x5XG1OV2P6uZZ5FSM9Ttw";

fn extractor() -> RustyPipeExtractor {
    RustyPipeExtractor::new(Path::new(".agent-tmp/rp-storage")).expect("rustypipe client builds")
}

fn tab_name(channel: &Channel, name: &str) -> String {
    channel
        .tabs
        .iter()
        .find(|tab| tab.name == name)
        .map(|tab| tab.data.clone())
        .unwrap_or_else(|| panic!("channel offers a {name} tab"))
}

fn first_stream_url(items: &[ContentItem]) -> String {
    assert_eq!(
        items.first().expect("items are non-empty").type_name(),
        "stream",
        "first item is a stream"
    );
    match items.first().expect("items are non-empty") {
        ContentItem::Stream(stream) => stream.url.clone().expect("stream has a url"),
        _ => panic!("type check above passed"),
    }
}

#[tokio::test]
#[ignore = "requires network access to YouTube"]
async fn net_channel_has_streams_and_tabs() {
    let channel = extractor()
        .channel(RICK_ASTLEY)
        .await
        .expect("channel works");
    assert!(
        !channel.name.as_deref().unwrap_or_default().is_empty(),
        "channel has a name"
    );
    assert!(
        !channel.related_streams.is_empty(),
        "channel returned streams"
    );
    assert!(
        first_stream_url(&channel.related_streams).starts_with("/watch?v="),
        "stream url starts with /watch?v="
    );
    let tab_names: Vec<&str> = channel.tabs.iter().map(|tab| tab.name.as_str()).collect();
    assert!(
        tab_names.contains(&"playlists"),
        "tabs contain playlists: {tab_names:?}"
    );
    assert!(
        channel.nextpage.is_some(),
        "channel returned a next-page token"
    );
}

#[tokio::test]
#[ignore = "requires network access to YouTube"]
async fn net_channel_next_page_is_non_empty() {
    let extractor = extractor();
    let channel = extractor.channel(RICK_ASTLEY).await.expect("channel works");
    let token = channel
        .nextpage
        .expect("channel returned a next-page token");
    let page = extractor
        .channel_next(RICK_ASTLEY, &token)
        .await
        .expect("next page works");
    assert!(
        !page.related_streams.is_empty(),
        "next page returned streams"
    );
}

#[tokio::test]
#[ignore = "requires network access to YouTube"]
async fn net_channel_playlists_tab_lists_playlists() {
    let extractor = extractor();
    let channel = extractor.channel(GOOGLE_DEVS).await.expect("channel works");
    let data = tab_name(&channel, "playlists");
    let page = extractor
        .channel_tab(&data, None)
        .await
        .expect("playlists tab works");
    assert!(
        !page.content.is_empty(),
        "the playlists tab returned playlists"
    );
    for item in &page.content {
        assert_eq!(item.type_name(), "playlist", "tab items are playlists");
    }
}

#[tokio::test]
#[ignore = "requires network access to YouTube"]
async fn net_channel_by_handle_resolves_to_same_id() {
    let extractor = extractor();
    let by_name = extractor
        .channel_by_name("@RickAstleyYT")
        .await
        .expect("@handle resolves");
    assert_eq!(by_name.id.as_deref(), Some(RICK_ASTLEY));
}

#[tokio::test]
#[ignore = "requires network access to YouTube"]
async fn net_channel_by_legacy_name_resolves() {
    let extractor = extractor();
    let by_name = extractor
        .channel_by_name("GoogleDevelopers")
        .await
        .expect("legacy name resolves");
    assert_eq!(
        by_name.id.as_deref(),
        Some(GOOGLE_DEVS),
        "legacy name resolves to the same channel id"
    );
}

/// Lofi Girl: a channel with streams that are live around the clock.
const LOFI_GIRL: &str = "UCSJ4gkVC6NrvII8umztf0Ow";

/// lib-6: the Live tab marks streams that are live now (our rustypipe
/// patch 7: lockup items keep their LIVE badge evidence).
#[tokio::test]
#[ignore = "requires network access to YouTube"]
async fn net_channel_live_tab_marks_live_streams() {
    let extractor = extractor();
    let channel = extractor.channel(LOFI_GIRL).await.expect("channel works");
    let data = tab_name(&channel, "livestreams");
    let page = extractor
        .channel_tab(&data, None)
        .await
        .expect("the live tab works");
    let live: Vec<_> = page
        .content
        .iter()
        .filter_map(|item| match item {
            ContentItem::Stream(stream) if stream.is_live => Some(stream),
            _ => None,
        })
        .collect();
    assert!(!live.is_empty(), "a 24/7 channel has a live stream");
    assert!(
        live.iter().all(|stream| stream.duration == -1),
        "live streams have no length"
    );
}

/// Kurzgesagt: a large channel whose header carries both a subscriber and a
/// video count (it once read the video count, 407, as the subscribers).
const KURZGESAGT: &str = "UCsXVk37bltHxD1rDPwtNM8Q";

#[tokio::test]
#[ignore = "requires network access to YouTube"]
async fn net_channel_subscriber_count_is_not_the_video_count() {
    let channel = extractor()
        .channel(KURZGESAGT)
        .await
        .expect("channel loads");
    assert!(
        channel.subscriber_count > 1_000_000,
        "subscriber count {} is the subscriber figure, not the video count",
        channel.subscriber_count
    );
}

/// The uploads carry views and a date (rustypipe patch 17: the channel's own
/// tab sends only the "views · date" row, once misread as the channel).
#[tokio::test]
#[ignore = "requires network access to YouTube"]
async fn net_channel_uploads_have_views_and_dates() {
    let channel = extractor()
        .channel(KURZGESAGT)
        .await
        .expect("channel loads");
    let streams: Vec<_> = channel
        .related_streams
        .iter()
        .filter_map(|item| match item {
            ContentItem::Stream(stream) => Some(stream),
            _ => None,
        })
        .collect();
    assert!(!streams.is_empty(), "the channel has uploads");
    for stream in streams.iter().take(5) {
        assert!(
            stream.views > 0,
            "views of {:?}: {}",
            stream.title,
            stream.views
        );
        assert!(
            stream
                .uploaded_date
                .as_deref()
                .is_some_and(|date| !date.is_empty()),
            "date of {:?}",
            stream.title
        );
    }
}

/// The Shorts tab lists shorts with thumbnails and views (rustypipe patch 18:
/// the 12-2026 `thumbnailViewModel` and `secondRow` fields).
#[tokio::test]
#[ignore = "requires network access to YouTube"]
async fn net_channel_shorts_tab_lists_shorts() {
    let extractor = extractor();
    let channel = extractor.channel(KURZGESAGT).await.expect("channel loads");
    let data = tab_name(&channel, "shorts");
    let page = extractor
        .channel_tab(&data, None)
        .await
        .expect("shorts tab loads");
    let shorts: Vec<_> = page
        .content
        .iter()
        .filter_map(|item| match item {
            ContentItem::Stream(stream) => Some(stream),
            _ => None,
        })
        .collect();
    assert!(!shorts.is_empty(), "the shorts tab has items");
    let first = shorts[0];
    assert!(
        first
            .thumbnail
            .as_deref()
            .is_some_and(|url| !url.is_empty()),
        "a thumbnail: {first:?}"
    );
    assert!(first.views > 0, "views: {first:?}");
}
