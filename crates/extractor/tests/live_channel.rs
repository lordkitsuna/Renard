//! End-to-end channel tests against YouTube (network access required).
//!
//! Run with `cargo test -p extractor -- --ignored`.

use std::path::Path;

use extractor::Extractor;
use extractor::RustyPipeExtractor;
use model::channel::Channel;
use model::search::ContentItem;

const RICK_ASTLEY: &str = "UCuAXFkgsw1L7xaCfnd5JJOw";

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
async fn channel_has_streams_and_tabs() {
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
async fn channel_next_page_is_non_empty() {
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
async fn channel_playlists_tab_lists_playlists() {
    let extractor = extractor();
    let channel = extractor.channel(RICK_ASTLEY).await.expect("channel works");
    let data = tab_name(&channel, "playlists");
    let page = extractor
        .channel_tab(&data, None)
        .await
        .expect("playlists tab works");
    // The channel may have no public playlists right now; when it has some,
    // every item must be a playlist.
    for item in &page.content {
        assert_eq!(item.type_name(), "playlist", "tab items are playlists");
    }
}

#[tokio::test]
#[ignore = "requires network access to YouTube"]
async fn channel_by_handle_resolves_to_same_id() {
    let extractor = extractor();
    let by_name = extractor
        .channel_by_name("@RickAstleyYT")
        .await
        .expect("@handle resolves");
    assert_eq!(by_name.id.as_deref(), Some(RICK_ASTLEY));
}

#[tokio::test]
#[ignore = "requires network access to YouTube"]
async fn channel_by_legacy_name_resolves() {
    let extractor = extractor();
    let by_name = extractor
        .channel_by_name("RickAstleyVEVO")
        .await
        .expect("legacy name resolves");
    assert!(
        !by_name.id.as_deref().unwrap_or_default().is_empty(),
        "legacy name resolves to a channel id"
    );
}
