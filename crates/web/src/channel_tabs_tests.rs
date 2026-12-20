//! Unit tests of the channel page sections.

use maud::html;
use model::channel::{Channel, ChannelTab};

use crate::channel_tabs::{TabKind, tab_data, tab_nav, tab_results};

const ID: &str = "UCaaaaaaaaaaaaaaaaaaaaaa";

fn channel(tabs: &[&str]) -> Channel {
    Channel {
        tabs: tabs
            .iter()
            .map(|name| ChannelTab {
                name: (*name).to_owned(),
                data: format!(r#"{{"channelId":"{ID}","tab":"{name}"}}"#),
            })
            .collect(),
        ..Channel::default()
    }
}

#[test]
fn the_tab_parameter_names_a_section() {
    assert_eq!(TabKind::parse(Some("shorts")), TabKind::Shorts);
    assert_eq!(TabKind::parse(Some("live")), TabKind::Live);
    assert_eq!(TabKind::parse(Some("playlists")), TabKind::Playlists);
    assert_eq!(TabKind::parse(Some("videos")), TabKind::Videos);
    assert_eq!(
        TabKind::parse(Some("nope")),
        TabKind::Videos,
        "unknown is Videos"
    );
    assert_eq!(TabKind::parse(None), TabKind::Videos);
    let channel = channel(&["livestreams"]);
    assert!(
        tab_data(&channel, TabKind::Live).is_some_and(|data| data.contains("livestreams")),
        "Live maps to the extractor's livestreams tab"
    );
    assert!(
        tab_data(&channel, TabKind::Shorts).is_none(),
        "no shorts tab"
    );
}

#[test]
fn the_pills_list_only_the_sections_the_channel_has() {
    let html = tab_nav(ID, &channel(&["shorts", "playlists"]), TabKind::Shorts).into_string();
    assert!(
        html.contains(&format!(r#"href="/ui/channel/{ID}""#)),
        "Videos: {html}"
    );
    assert!(
        html.contains(&format!(
            r#"<a class="active" href="/ui/channel/{ID}?tab=shorts" aria-current="page">Shorts</a>"#
        )),
        "the current section is marked: {html}"
    );
    assert!(html.contains("?tab=playlists"), "Playlists: {html}");
    assert!(!html.contains("?tab=live"), "no Live section: {html}");
    let lone = tab_nav(ID, &channel(&[]), TabKind::Videos).into_string();
    assert!(
        lone.is_empty(),
        "no pills when Videos is the only section: {lone}"
    );
}

#[test]
fn a_section_page_carries_its_data_into_load_more() {
    let cards = vec![html! { div class="card" { "x" } }];
    let html = tab_results(
        ID,
        TabKind::Playlists,
        r#"{"tab":"playlists"}"#,
        &cards,
        Some("t 2"),
    )
    .into_string();
    assert!(
        html.contains(&format!(
            "/ui/channel/{ID}/more?tab=playlists&amp;data=%7B%22tab%22%3A%22playlists%22%7D&amp;page=t%202"
        )),
        "load-more keeps the section and its data: {html}"
    );
    let empty = tab_results(ID, TabKind::Live, "{}", &[], None).into_string();
    assert!(
        empty.contains("Nothing here yet."),
        "an empty section: {empty}"
    );
}
