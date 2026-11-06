//! End-to-end playlist tests against YouTube (network access required).
//!
//! Run with `cargo test -p extractor -- --ignored`.

use std::path::Path;

use extractor::Extractor;
use extractor::RustyPipeExtractor;
use model::search::ContentItem;

/// Google for Developers' uploads (UU) playlist.
const GOOGLE_DEVS_UPLOADS: &str = "UU_x5XG1OV2P6uZZ5FSM9Ttw";
/// Google for Developers' channel.
const GOOGLE_DEVS: &str = "UC_x5XG1OV2P6uZZ5FSM9Ttw";
/// A public playlist used by rustypipe's own integration tests.
const PLAYLIST: &str = "PLT2w2oBf1TZKyvY_M6JsASs73m-wjLzH5";

fn extractor() -> RustyPipeExtractor {
    RustyPipeExtractor::new(Path::new(".agent-tmp/rp-storage")).expect("rustypipe client builds")
}

fn first_stream_url(items: &[ContentItem]) -> String {
    match items.first().expect("items are non-empty") {
        ContentItem::Stream(stream) => stream.url.clone().expect("stream has a url"),
        _ => panic!("expected a stream item"),
    }
}

// Parked: rustypipe 0.11.4 playlist fails on all playlists with
// InvalidData "itemSectionRenderer empty" (PLAN.md Known issues).
// Run with --ignored known_broken.
#[tokio::test]
#[ignore = "requires network access to YouTube"]
async fn playlist_known_broken_has_streams_and_uploader() {
    let playlist = extractor()
        .playlist(PLAYLIST)
        .await
        .expect("playlist works");
    assert!(
        !playlist.name.as_deref().unwrap_or_default().is_empty(),
        "playlist has a name"
    );
    assert!(playlist.videos > 0, "playlist reports a video count");
    assert!(
        !playlist.related_streams.is_empty(),
        "playlist returned streams"
    );
    assert!(
        first_stream_url(&playlist.related_streams).starts_with("/watch?v="),
        "stream url starts with /watch?v="
    );
    assert!(
        playlist.nextpage.is_some(),
        "playlist returned a next-page token"
    );
    assert!(
        !playlist.uploader.as_deref().unwrap_or_default().is_empty(),
        "playlist has an uploader name"
    );
    let uploader_url = playlist
        .uploader_url
        .as_deref()
        .expect("playlist has an uploader url");
    assert!(
        uploader_url.starts_with("/channel/UC"),
        "uploader url points at a channel"
    );
}

// Parked: rustypipe 0.11.4 playlist fails on all playlists with
// InvalidData "itemSectionRenderer empty" (PLAN.md Known issues).
// Run with --ignored known_broken.
#[tokio::test]
#[ignore = "requires network access to YouTube"]
async fn playlist_next_known_broken_differs_from_first() {
    let extractor = extractor();
    let playlist = extractor.playlist(PLAYLIST).await.expect("playlist works");
    let token = playlist
        .nextpage
        .expect("playlist returned a next-page token");
    let page = extractor
        .playlist_next(PLAYLIST, &token)
        .await
        .expect("next page works");
    assert!(
        !page.related_streams.is_empty(),
        "next page returned streams"
    );
    let first_url = first_stream_url(&playlist.related_streams);
    let next_url = first_stream_url(&page.related_streams);
    assert_ne!(
        first_url, next_url,
        "the next page does not repeat the first item"
    );
}

// Parked: rustypipe 0.11.4 playlist fails on uploads (UU) playlists with
// InvalidData "itemSectionRenderer empty" (PLAN.md Known issues).
// Run with --ignored known_broken.
#[tokio::test]
#[ignore = "requires network access to YouTube"]
async fn uploads_playlist_known_broken_has_streams_and_uploader() {
    let playlist = extractor()
        .playlist(GOOGLE_DEVS_UPLOADS)
        .await
        .expect("playlist works");
    assert!(
        !playlist.name.as_deref().unwrap_or_default().is_empty(),
        "playlist has a name"
    );
    assert!(
        !playlist.related_streams.is_empty(),
        "playlist returned streams"
    );
    assert!(
        first_stream_url(&playlist.related_streams).starts_with("/watch?v="),
        "stream url starts with /watch?v="
    );
    assert!(
        playlist.nextpage.is_some(),
        "playlist returned a next-page token"
    );
    assert_eq!(
        playlist.uploader_url.as_deref(),
        Some(format!("/channel/{GOOGLE_DEVS}").as_str()),
        "uploader url points at the owning channel"
    );
}
