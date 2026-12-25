//! Twitch in the search page (twitch-search-1).

use model::SearchFilter;

use api::{TwitchChannelHit, TwitchSearch, TwitchStreamHit};

use crate::feed_filter::FeedSource;
use crate::search_twitch::{search_url, source_tabs, twitch_results, twitch_row};

fn proxy(url: &str) -> Option<String> {
    Some(format!("/proxy/img?u={url}"))
}

fn found() -> TwitchSearch {
    TwitchSearch {
        channels: vec![TwitchChannelHit {
            id: "1".to_owned(),
            login: "lofigirl".to_owned(),
            name: "LofiGirl".to_owned(),
            avatar_url: Some("https://static-cdn.jtvnw.net/a.png".to_owned()),
            followers: Some(12_000),
            live: true,
        }],
        streams: vec![TwitchStreamHit {
            login: "lofigirl".to_owned(),
            name: "LofiGirl".to_owned(),
            title: "beats to relax".to_owned(),
            viewers: Some(5_000),
            preview_url: Some("https://static-cdn.jtvnw.net/p.jpg".to_owned()),
            game: Some("Music".to_owned()),
            started_ms: None,
        }],
    }
}

#[test]
fn search_links_keep_the_query_filter_and_service() {
    assert_eq!(
        search_url("lo fi", SearchFilter::Channels, FeedSource::Twitch),
        "/ui/search?q=lo%20fi&filter=channels&source=twitch"
    );
    assert_eq!(
        search_url("x", SearchFilter::Videos, FeedSource::All),
        "/ui/search?q=x&filter=videos",
        "All adds nothing"
    );
    let tabs = source_tabs("x", SearchFilter::Videos, FeedSource::YouTube).into_string();
    assert!(
        tabs.contains(r#"class="active" href="/ui/search?q=x&amp;filter=videos&amp;source=youtube" aria-current="page">YouTube"#),
        "{tabs}"
    );
    assert!(
        tabs.contains(r#"href="/ui/search?q=x&amp;filter=videos">All</a>"#),
        "{tabs}"
    );
}

#[test]
fn the_row_shows_a_few_results_and_links_to_the_rest() {
    let row = twitch_row("lofi", SearchFilter::Videos, &found(), &proxy).into_string();
    assert!(row.contains("On Twitch"), "{row}");
    assert!(row.contains("beats to relax"));
    assert!(
        row.contains(r#"href="/ui/tw/lofigirl""#),
        "cards open the channel page"
    );
    assert!(row.contains("LIVE"), "the stream is marked live");
    assert!(row.contains("5.0K watching"), "the viewer count: {row}");
    assert!(row.contains("followers"), "Twitch counts followers: {row}");
    assert!(
        row.contains("/proxy/img?u=https://static-cdn.jtvnw.net/p.jpg"),
        "images through the proxy"
    );
    assert!(row.contains("/ui/search?q=lofi&amp;filter=videos&amp;source=twitch"));

    let nothing = twitch_row(
        "lofi",
        SearchFilter::Videos,
        &TwitchSearch::default(),
        &proxy,
    );
    assert!(nothing.into_string().is_empty(), "no row without results");
}

#[test]
fn the_twitch_view_says_when_there_is_nothing() {
    let full = twitch_results("lofi", Some(&found()), &proxy).into_string();
    assert!(
        full.contains("Live now") && full.contains("Channels"),
        "{full}"
    );
    let none = twitch_results("zzz", Some(&TwitchSearch::default()), &proxy).into_string();
    assert!(
        none.contains("No Twitch channels or live streams"),
        "{none}"
    );
    let down = twitch_results("lofi", None, &proxy).into_string();
    assert!(down.contains("Twitch search is unavailable"), "{down}");
}
