//! The sections of the channel page (ux-4): Videos (the default), Shorts,
//! Live and Playlists, as pills under the header. A section other than
//! Videos is read through the extractor's `channel_tab` with the opaque tab
//! data the channel answer carries; its load-more requests carry that data
//! back, so a further page needs no second channel lookup.

use maud::{Markup, html};
use model::channel::Channel;
use model::search::ContentItem;

use crate::search::card_for;
use crate::urlenc::url_encode;

/// The longest tab data a load-more request may carry.
pub(crate) const MAX_TAB_DATA: usize = 1_000;

/// One section of the channel page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TabKind {
    /// The uploads (the channel answer's own items).
    Videos,
    /// The Shorts tab.
    Shorts,
    /// Past and current live streams.
    Live,
    /// The channel's playlists.
    Playlists,
}

impl TabKind {
    /// Every section, in page order.
    const ALL: [TabKind; 4] = [
        TabKind::Videos,
        TabKind::Shorts,
        TabKind::Live,
        TabKind::Playlists,
    ];

    /// The section named by the `tab` query parameter; anything else
    /// (including a missing value) is Videos.
    pub(crate) fn parse(raw: Option<&str>) -> Self {
        match raw {
            Some("shorts") => TabKind::Shorts,
            Some("live") => TabKind::Live,
            Some("playlists") => TabKind::Playlists,
            _ => TabKind::Videos,
        }
    }

    /// The `tab` query value of the section.
    pub(crate) fn param(self) -> &'static str {
        match self {
            TabKind::Videos => "videos",
            TabKind::Shorts => "shorts",
            TabKind::Live => "live",
            TabKind::Playlists => "playlists",
        }
    }

    /// The extractor's name of the section's tab.
    fn tab_name(self) -> &'static str {
        match self {
            TabKind::Videos => "videos",
            TabKind::Shorts => "shorts",
            TabKind::Live => "livestreams",
            TabKind::Playlists => "playlists",
        }
    }

    /// The pill label.
    fn label(self) -> &'static str {
        match self {
            TabKind::Videos => "Videos",
            TabKind::Shorts => "Shorts",
            TabKind::Live => "Live",
            TabKind::Playlists => "Playlists",
        }
    }
}

/// The opaque data of `tab` in `channel`'s tab list, when the channel has
/// that section.
pub(crate) fn tab_data(channel: &Channel, tab: TabKind) -> Option<&str> {
    channel
        .tabs
        .iter()
        .find(|entry| entry.name == tab.tab_name())
        .map(|entry| entry.data.as_str())
}

/// The URL of `tab` on the page of channel `id`.
fn tab_href(id: &str, tab: TabKind) -> String {
    match tab {
        TabKind::Videos => format!("/ui/channel/{id}"),
        other => format!("/ui/channel/{id}?tab={}", other.param()),
    }
}

/// The section pills of channel `id`: Videos and every section the channel
/// has, `current` marked. Nothing when Videos is the only section.
pub(crate) fn tab_nav(id: &str, channel: &Channel, current: TabKind) -> Markup {
    let tabs: Vec<TabKind> = TabKind::ALL
        .into_iter()
        .filter(|tab| *tab == TabKind::Videos || tab_data(channel, *tab).is_some())
        .collect();
    if tabs.len() < 2 {
        return html! {};
    }
    html! {
        nav class="feed-toggle channel-tabs" aria-label="Channel sections" {
            @for tab in tabs {
                @if tab == current {
                    a class="active" href=(tab_href(id, tab)) aria-current="page" { (tab.label()) }
                } @else {
                    a href=(tab_href(id, tab)) { (tab.label()) }
                }
            }
        }
    }
}

/// The cards of one section page, in the extractor's order.
pub(crate) fn tab_cards(items: &[ContentItem]) -> Vec<Markup> {
    items.iter().map(card_for).collect()
}

/// The load-more control of a section page.
pub(crate) fn tab_load_more(id: &str, tab: TabKind, data: &str, token: &str) -> Markup {
    let url = format!(
        "/ui/channel/{id}/more?tab={}&data={}&page={}",
        tab.param(),
        url_encode(data),
        url_encode(token)
    );
    html! {
        button hx-get=(url) hx-target="this" hx-swap="outerHTML" type="button" class="load-more" {
            "Load more"
        }
    }
}

/// The cards of a section page and, when a further page exists, its
/// load-more control; a hint when the section is empty.
pub(crate) fn tab_results(
    id: &str,
    tab: TabKind,
    data: &str,
    cards: &[Markup],
    nextpage: Option<&str>,
) -> Markup {
    if cards.is_empty() && nextpage.is_none() {
        return html! { p class="search-hint" { "Nothing here yet." } };
    }
    html! {
        div class="results" {
            @for card in cards { (card) }
        }
        @if let Some(token) = nextpage {
            (tab_load_more(id, tab, data, token))
        }
    }
}

/// The section body when its page could not be read.
pub(crate) fn tab_unavailable() -> Markup {
    html! {
        p class="search-hint" {
            "This section could not be loaded. Please try again in a minute."
        }
    }
}
