//! End-to-end search tests against YouTube (network access required).
//!
//! Run with `cargo test -p extractor -- --ignored`.

use std::path::Path;

use extractor::Extractor;
use extractor::RustyPipeExtractor;
use model::music_search::MusicSearchKind;
use model::search::{ContentItem, SearchFilter};

fn extractor() -> RustyPipeExtractor {
    RustyPipeExtractor::new(Path::new(".agent-tmp/rp-storage")).expect("rustypipe client builds")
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
async fn net_search_videos_are_streams() {
    let result = extractor()
        .search("rick astley", SearchFilter::Videos)
        .await
        .expect("search works");
    assert!(!result.items.is_empty(), "search returned items");
    for item in &result.items {
        assert_eq!(item.type_name(), "stream", "all items are streams");
        let ContentItem::Stream(stream) = item else {
            panic!("type check above passed");
        };
        let url = stream.url.as_deref().unwrap_or_default();
        assert!(
            url.starts_with("/watch?v="),
            "stream url {url} starts with /watch?v="
        );
    }
}

#[tokio::test]
#[ignore = "requires network access to YouTube"]
async fn net_search_channels_are_channels() {
    let result = extractor()
        .search("rick astley", SearchFilter::Channels)
        .await
        .expect("search works");
    assert!(!result.items.is_empty(), "search returned items");
    for item in &result.items {
        assert_eq!(item.type_name(), "channel", "all items are channels");
        let ContentItem::Channel(channel) = item else {
            panic!("type check above passed");
        };
        assert!(
            channel.url.starts_with("/channel/"),
            "channel url {} starts with /channel/",
            channel.url
        );
    }
}

#[tokio::test]
#[ignore = "requires network access to YouTube"]
async fn net_search_playlists_are_playlists() {
    let result = extractor()
        .search("rick astley", SearchFilter::Playlists)
        .await
        .expect("search works");
    assert!(!result.items.is_empty(), "search returned items");
    for item in &result.items {
        assert_eq!(item.type_name(), "playlist", "all items are playlists");
        let ContentItem::Playlist(playlist) = item else {
            panic!("type check above passed");
        };
        assert!(
            playlist.url.starts_with("/playlist?list="),
            "playlist url {} starts with /playlist?list=",
            playlist.url
        );
    }
}

#[tokio::test]
#[ignore = "requires network access to YouTube"]
async fn net_search_next_page_differs_from_first() {
    let extractor = extractor();
    let first = extractor
        .search("rick astley", SearchFilter::Videos)
        .await
        .expect("search works");
    assert!(!first.items.is_empty(), "search returned items");
    let token = first.nextpage.expect("search returned a next-page token");
    let second = extractor
        .search_next(&token)
        .await
        .expect("next page works");
    assert!(!second.items.is_empty(), "next page returned items");
    assert_ne!(
        first_stream_url(&first.items),
        first_stream_url(&second.items),
        "next page starts with a different item"
    );
}

#[tokio::test]
#[ignore = "requires network access to YouTube"]
async fn net_suggestions_are_non_empty() {
    let suggestions = extractor()
        .suggestions("rick ast")
        .await
        .expect("suggestions work");
    assert!(!suggestions.is_empty(), "suggestions returned");
}

#[tokio::test]
#[ignore = "requires network access to YouTube"]
async fn net_music_search_songs_are_streams() {
    let result = extractor()
        .music_search("aespa", MusicSearchKind::Songs)
        .await
        .expect("music search works");
    assert!(
        result.items.len() >= 5,
        "expected at least 5 song items, got {}",
        result.items.len()
    );
    for item in &result.items {
        assert_eq!(item.type_name(), "stream", "all items are streams");
        let ContentItem::Stream(stream) = item else {
            panic!("type check above passed");
        };
        let url = stream.url.as_deref().unwrap_or_default();
        assert!(
            url.starts_with("/watch?v="),
            "song url {url} starts with /watch?v="
        );
    }
}

#[tokio::test]
#[ignore = "requires network access to YouTube"]
async fn net_music_search_albums_are_albums() {
    let result = extractor()
        .music_search("aespa", MusicSearchKind::Albums)
        .await
        .expect("music search works");
    assert!(
        result.items.len() >= 5,
        "expected at least 5 album items, got {}",
        result.items.len()
    );
    let total = result.items.len() as u32;
    let mut album_urls = 0u32;
    for item in &result.items {
        assert_eq!(item.type_name(), "playlist", "all items are playlists");
        let ContentItem::Playlist(playlist) = item else {
            panic!("type check above passed");
        };
        if playlist.url.starts_with("/playlist?list=OLAK5uy_") {
            album_urls += 1;
        }
    }
    assert!(
        album_urls * 2 >= total,
        "expected at least half to be album playlists (got {album_urls} of {total})"
    );
}

#[tokio::test]
#[ignore = "requires network access to YouTube"]
async fn net_music_search_songs_next_page() {
    let extractor = extractor();
    let first = extractor
        .music_search("aespa", MusicSearchKind::Songs)
        .await
        .expect("music search works");
    assert!(!first.items.is_empty(), "search returned items");
    let token = first
        .nextpage
        .expect("music search returned a next-page token");
    let second = extractor
        .music_search_next(&token)
        .await
        .expect("music next page works");
    assert!(!second.items.is_empty(), "next page returned items");
}
