//! Twitch in the search page (twitch-search-1): the source buttons (All /
//! YouTube / Twitch), the row of Twitch results above the YouTube ones on
//! "All", and the full Twitch results on "Twitch".
//!
//! Twitch search has one page only (no cursor without an integrity token)
//! and finds channels and live streams, not saved broadcasts.

use maud::{Markup, html};
use model::SearchFilter;

use api::{TwitchChannelHit, TwitchSearch, TwitchStreamHit};

use crate::card::{CardItem, ChannelCard, ItemKind, channel_card, item_card};
use crate::feed_filter::FeedSource;
use crate::urlenc::url_encode;

/// How many streams and channels the row on "All" shows.
const ROW_SIZE: usize = 4;

/// The search URL of `q` with this filter and source.
pub fn search_url(q: &str, filter: SearchFilter, source: FeedSource) -> String {
    let mut url = format!("/ui/search?q={}&filter={}", url_encode(q), filter.as_str());
    if let Some(source) = source.param() {
        url.push_str("&source=");
        url.push_str(source);
    }
    url
}

/// The All / YouTube / Twitch buttons of a search, keeping the query and
/// the YouTube result type.
pub fn source_tabs(q: &str, filter: SearchFilter, source: FeedSource) -> Markup {
    let choices: Vec<(bool, String, &str)> = [
        (FeedSource::All, "All"),
        (FeedSource::YouTube, "YouTube"),
        (FeedSource::Twitch, "Twitch"),
    ]
    .into_iter()
    .map(|(choice, label)| (choice == source, search_url(q, filter, choice), label))
    .collect();
    html! {
        nav class="feed-toggle search-sources" aria-label="Service" {
            @for (active, href, label) in choices {
                @if active {
                    a class="active" href=(href) aria-current="page" { (label) }
                } @else {
                    a href=(href) { (label) }
                }
            }
        }
    }
}

/// The card of a live stream: it opens the channel page, where it plays.
/// `proxy` routes Twitch's CDN images through the instance.
pub fn stream_card(hit: &TwitchStreamHit, proxy: &dyn Fn(&str) -> Option<String>) -> Markup {
    let page = format!("/ui/tw/{}", hit.login);
    let title = if hit.title.is_empty() {
        hit.name.clone()
    } else {
        hit.title.clone()
    };
    item_card(&CardItem {
        kind: ItemKind::Live,
        title,
        url: page.clone(),
        thumbnail: hit.preview_url.as_deref().and_then(proxy),
        channel_name: Some(hit.name.clone()),
        channel_url: Some(page),
        duration_secs: None,
        views: None,
        published_text: hit.game.clone(),
        live_viewers: hit.viewers.and_then(|count| u64::try_from(count).ok()),
    })
}

/// The card of a channel.
pub fn channel_hit_card(hit: &TwitchChannelHit, proxy: &dyn Fn(&str) -> Option<String>) -> Markup {
    channel_card(&ChannelCard {
        name: hit.name.clone(),
        avatar: hit.avatar_url.as_deref().and_then(proxy),
        subscribers: hit.followers.unwrap_or(-1),
        followers: true,
        verified: false,
        url: Some(format!("/ui/tw/{}", hit.login)),
    })
}

/// The row above the YouTube results on "All": a few live streams and
/// channels and a link to the rest. Nothing when Twitch found nothing (or
/// did not answer: the YouTube results still show).
pub fn twitch_row(
    q: &str,
    filter: SearchFilter,
    found: &TwitchSearch,
    proxy: &dyn Fn(&str) -> Option<String>,
) -> Markup {
    if found.streams.is_empty() && found.channels.is_empty() {
        return html! {};
    }
    let streams: Vec<Markup> = found
        .streams
        .iter()
        .take(ROW_SIZE)
        .map(|hit| stream_card(hit, proxy))
        .collect();
    let channels: Vec<Markup> = found
        .channels
        .iter()
        .take(ROW_SIZE)
        .map(|hit| channel_hit_card(hit, proxy))
        .collect();
    let more = search_url(q, filter, FeedSource::Twitch);
    html! {
        section class="search-twitch" aria-label="On Twitch" {
            h2 class="search-section" { "On Twitch" }
            @if !streams.is_empty() {
                div class="results" { @for card in streams { (card) } }
            }
            @if !channels.is_empty() {
                div class="results" { @for card in channels { (card) } }
            }
            a class="search-more" href=(more) { "All Twitch results" }
        }
    }
}

/// The results of "Twitch": the live streams, then the channels; a note
/// when Twitch found nothing or could not answer.
pub fn twitch_results(
    q: &str,
    found: Option<&TwitchSearch>,
    proxy: &dyn Fn(&str) -> Option<String>,
) -> Markup {
    let Some(found) = found else {
        return html! {
            p class="search-hint" { "Twitch search is unavailable right now. Please try again in a minute." }
        };
    };
    if found.streams.is_empty() && found.channels.is_empty() {
        return html! {
            p class="search-hint" { (format!("No Twitch channels or live streams for “{q}”.")) }
        };
    }
    let streams: Vec<Markup> = found
        .streams
        .iter()
        .map(|hit| stream_card(hit, proxy))
        .collect();
    let channels: Vec<Markup> = found
        .channels
        .iter()
        .map(|hit| channel_hit_card(hit, proxy))
        .collect();
    html! {
        @if !streams.is_empty() {
            h2 class="search-section" { "Live now" }
            div class="results" { @for card in streams { (card) } }
        }
        @if !channels.is_empty() {
            h2 class="search-section" { "Channels" }
            div class="results" { @for card in channels { (card) } }
        }
        p class="search-hint" { "Twitch search finds channels and live streams; past broadcasts are on each channel's page." }
    }
}

#[cfg(test)]
#[path = "search_twitch_tests.rs"]
mod tests;
