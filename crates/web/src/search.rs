//! The server-rendered search page: the full page and the layout-free
//! load-more fragment, both built on the extractor's public `search` and
//! `search_next` core.

use std::collections::HashMap;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse, Response};
use extractor::Extractor;
use maud::{Markup, html};
use model::{ChannelItem, ContentItem, PlaylistItem, SearchFilter, StreamItem};

use api::{ApiState, WebSession, WebSessionRejection};

use crate::card::{
    CardItem, ChannelCard, PlaylistCard, channel_card, item_card, playlist_card, stream_kind,
};
use crate::feed_filter::{FeedSource, source_requested};
use crate::layout::{SessionView, layout};
use crate::search_twitch::{search_url, source_tabs, twitch_results, twitch_row};
use crate::urlenc::{url_decode, url_encode};

/// The maximum length of a search query: everything beyond is dropped.
const MAX_QUERY_CHARS: usize = 200;

/// The `filter` parameter of `/ui/search`: `all`, `channels` and
/// `playlists` are honoured, everything else (including a missing value)
/// means videos.
pub fn parse_filter(raw: Option<&str>) -> SearchFilter {
    match raw {
        Some("all") => SearchFilter::All,
        Some("channels") => SearchFilter::Channels,
        Some("playlists") => SearchFilter::Playlists,
        _ => SearchFilter::Videos,
    }
}

/// The first [`MAX_QUERY_CHARS`] characters of `q`.
pub fn truncate_q(q: &str) -> String {
    q.chars().take(MAX_QUERY_CHARS).collect()
}

/// The value of the `key` query parameter of `url`, percent-decoded.
fn param(url: &str, key: &str) -> Option<String> {
    let query = url.split_once('?')?.1;
    for pair in query.split('&') {
        let Some((name, value)) = pair.split_once('=') else {
            continue;
        };
        if name == key {
            return Some(url_decode(value));
        }
    }
    None
}

/// The watch link of a stream item: the `v` parameter of its URL, else no
/// link.
fn watch_url(stream_url: &Option<String>) -> String {
    stream_url
        .as_deref()
        .and_then(|url| param(url, "v"))
        .map(|id| format!("/ui/watch?v={id}"))
        .unwrap_or_default()
}

/// The channel link of an item: the last non-empty path segment of the
/// uploader URL, else no link.
fn channel_url(uploader_url: &Option<String>) -> Option<String> {
    let id = uploader_url
        .as_deref()?
        .split('/')
        .rev()
        .find(|segment| !segment.is_empty())?;
    Some(format!("/ui/channel/{id}"))
}

/// The playlist link of a playlist item: the `list` parameter of its URL,
/// else no link.
fn playlist_url(playlist_url: &str) -> Option<String> {
    param(playlist_url, "list").map(|id| format!("/ui/playlist/{id}"))
}

/// The feed card of a stream search item: a live stream only on positive
/// live evidence from the source (`is_live`), a regular video otherwise;
/// an unknown duration alone never marks the card as live.
pub fn stream_card(item: &StreamItem) -> CardItem {
    let kind = stream_kind(item.is_live, item.duration);
    CardItem {
        kind,
        title: item.title.clone().unwrap_or_default(),
        url: watch_url(&item.url),
        thumbnail: item.thumbnail.clone().filter(|t| !t.is_empty()),
        channel_name: item.uploader_name.clone(),
        channel_url: channel_url(&item.uploader_url),
        duration_secs: (item.duration >= 0).then_some(item.duration as u64),
        views: if item.views < 0 {
            None
        } else {
            Some(item.views as u64)
        },
        published_text: item.uploaded_date.clone(),
        live_viewers: None,
    }
}

/// The channel card of a channel search item.
pub fn channel_card_view(item: &ChannelItem) -> ChannelCard {
    ChannelCard {
        name: item.name.clone().unwrap_or_default(),
        avatar: Some(item.thumbnail.clone()).filter(|t| !t.is_empty()),
        subscribers: item.subscribers,
        followers: false,
        verified: item.verified,
        url: channel_url(&Some(item.url.clone())),
    }
}

/// The playlist card of a playlist search item.
pub fn playlist_card_view(item: &PlaylistItem) -> PlaylistCard {
    PlaylistCard {
        title: item.name.clone().unwrap_or_default(),
        thumbnail: Some(item.thumbnail.clone()).filter(|t| !t.is_empty()),
        uploader: item.uploader_name.clone(),
        videos: item.videos,
        url: playlist_url(&item.url),
    }
}

/// The card HTML of one search item.
pub fn card_for(item: &ContentItem) -> Markup {
    match item {
        ContentItem::Stream(stream) => item_card(&stream_card(stream)),
        ContentItem::Channel(channel) => channel_card(&channel_card_view(channel)),
        ContentItem::Playlist(playlist) => playlist_card(&playlist_card_view(playlist)),
    }
}

/// The load-more control: a plain button the layout's htmx swaps in place
/// with the next fragment.
pub fn load_more(q: &str, filter: SearchFilter, token: &str) -> Markup {
    let url = format!(
        "/ui/search/more?q={}&filter={}&page={}",
        url_encode(q),
        filter.as_str(),
        url_encode(token)
    );
    html! {
        button hx-get=(url) hx-target="this" hx-swap="outerHTML" type="button" class="load-more" {
            "Load more"
        }
    }
}

/// The result-type pills of a search (ux-3): Videos, Channels, Playlists
/// and All, each a plain link keeping the query (and the service), the
/// current one marked.
pub fn filter_tabs(q: &str, filter: SearchFilter, source: FeedSource) -> Markup {
    let tabs = [
        (SearchFilter::Videos, "Videos"),
        (SearchFilter::Channels, "Channels"),
        (SearchFilter::Playlists, "Playlists"),
        (SearchFilter::All, "All"),
    ];
    html! {
        nav class="feed-toggle search-filters" aria-label="Result type" {
            @for (tab, label) in tabs {
                @let href = search_url(q, tab, source);
                @if tab == filter {
                    a class="active" href=(href) aria-current="page" { (label) }
                } @else {
                    a href=(href) { (label) }
                }
            }
        }
    }
}

/// The body of the full search page, YouTube and Twitch together.
#[cfg(test)]
pub fn search_body(
    q: &str,
    filter: SearchFilter,
    cards: &[Markup],
    nextpage: Option<&str>,
) -> Markup {
    search_body_in(q, filter, FeedSource::All, cards, nextpage)
}

/// The header of a search with a query (twitch-search-1): the service
/// buttons and, on "All", the Twitch row, which htmx loads after the page
/// so the YouTube results never wait on Twitch.
fn search_header(q: &str, filter: SearchFilter, source: FeedSource) -> Markup {
    let row = format!(
        "/ui/search/twitch?q={}&filter={}",
        url_encode(q),
        filter.as_str()
    );
    html! {
        (source_tabs(q, filter, source))
        @if source == FeedSource::All {
            div class="search-twitch-slot" hx-get=(row) hx-trigger="load" hx-swap="outerHTML" {}
        }
    }
}

/// [`search_body`] for one service's buttons: YouTube's results, with the
/// Twitch row on "All".
pub fn search_body_in(
    q: &str,
    filter: SearchFilter,
    source: FeedSource,
    cards: &[Markup],
    nextpage: Option<&str>,
) -> Markup {
    if q.is_empty() {
        html! {
            div class="search-results" {
                p class="search-hint" { "Enter a query above to search." }
            }
        }
    } else if cards.is_empty() {
        html! {
            div class="search-results" {
                (search_header(q, filter, source))
                (filter_tabs(q, filter, source))
                p class="search-hint" { (format!("No results for “{q}”.")) }
            }
        }
    } else {
        html! {
            div class="search-results" {
                (search_header(q, filter, source))
                (filter_tabs(q, filter, source))
                div class="results" {
                    @for card in cards { (card) }
                }
                @if let Some(token) = nextpage {
                    (load_more(q, filter, token))
                }
            }
        }
    }
}

/// The body of the load-more fragment: the cards of one page and, when a
/// further page exists, the next load-more control.
pub fn fragment_body(
    q: &str,
    filter: SearchFilter,
    cards: &[Markup],
    nextpage: Option<&str>,
) -> Markup {
    html! {
        div class="results" {
            @for card in cards { (card) }
        }
        @if let Some(token) = nextpage {
            (load_more(q, filter, token))
        }
    }
}

/// A friendly search error inside the layout shell, without internals.
fn error_page(q: &str, session: Option<&SessionView>) -> Response {
    let body = html! {
        h1 { "Search is temporarily unavailable" }
        p { "The extractor could not answer. Please try again in a minute." }
    };
    (
        StatusCode::BAD_GATEWAY,
        Html(layout("Search", session, q, body).into_string()),
    )
        .into_response()
}

/// The page of a search result: the layout shell, the cards, and the
/// load-more control.
fn page_response(
    q: &str,
    (filter, source): (SearchFilter, FeedSource),
    session: Option<&SessionView>,
    items: &[ContentItem],
    nextpage: Option<&str>,
) -> Response {
    let cards: Vec<Markup> = items.iter().map(card_for).collect();
    Html(
        layout(
            "Search",
            session,
            q,
            search_body_in(q, filter, source, &cards, nextpage),
        )
        .into_string(),
    )
    .into_response()
}

/// The image of Twitch's CDN through the instance's image proxy.
fn twitch_image<E>(state: &ApiState<E>, url: &str) -> Option<String> {
    api::proxy_images::proxy_any_image(
        Some(url.to_owned()),
        &state.public_url_proxy_base,
        state.hash_secret.as_deref(),
    )
}

/// `GET /ui/search?q=<query>&filter=<all|videos|channels|playlists>`: the
/// full search page; an empty or whitespace query shows the form with no
/// results, and an extractor failure is a friendly 502 without internals.
pub async fn search_page<E>(
    state: State<ApiState<E>>,
    session: Result<WebSession, WebSessionRejection>,
    query: Query<HashMap<String, String>>,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    let q = truncate_q(query.get("q").map(String::as_str).unwrap_or("").trim());
    let filter = parse_filter(query.get("filter").map(String::as_str));
    let source = source_requested(&query);
    let view = session.ok().map(|s| SessionView::from_session(&s));
    if q.is_empty() {
        return page_response(&q, (filter, source), view.as_ref(), &[], None);
    }
    if source == FeedSource::Twitch {
        let found = state.0.twitch.search(&q).await.ok();
        let proxy = |url: &str| twitch_image(&state.0, url);
        let body = html! {
            div class="search-results" {
                (source_tabs(&q, filter, source))
                (twitch_results(&q, found.as_ref(), &proxy))
            }
        };
        return Html(layout("Search", view.as_ref(), &q, body).into_string()).into_response();
    }
    match state.0.extractor.search(&q, filter).await {
        Ok(result) => page_response(
            &q,
            (filter, source),
            view.as_ref(),
            &result.items,
            result.nextpage.as_deref(),
        ),
        Err(_) => error_page(&q, view.as_ref()),
    }
}

/// `GET /ui/search/more`: the load-more fragment of one search page. The
/// `page` parameter carries the extractor's opaque next-page token, and
/// errors render as a swappable fragment (200 with an error box) instead
/// of a full page.
pub async fn search_more<E>(
    state: State<ApiState<E>>,
    query: Query<HashMap<String, String>>,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    let q = truncate_q(query.get("q").map(String::as_str).unwrap_or("").trim());
    let filter = parse_filter(query.get("filter").map(String::as_str));
    let page = query
        .get("page")
        .map(String::as_str)
        .unwrap_or("")
        .to_string();
    if page.is_empty() {
        return fragment_error();
    }
    match state.0.extractor.search_next(&page).await {
        Ok(result) => {
            let cards: Vec<Markup> = result.items.iter().map(card_for).collect();
            Html(fragment_body(&q, filter, &cards, result.nextpage.as_deref()).into_string())
                .into_response()
        }
        Err(_) => fragment_error(),
    }
}

/// `GET /ui/search/twitch?q=&filter=`: the Twitch row of an "All" search
/// (twitch-search-1), loaded by htmx after the page. Empty when Twitch
/// finds nothing or does not answer: the YouTube results stand alone.
pub async fn search_twitch_row<E>(
    state: State<ApiState<E>>,
    query: Query<HashMap<String, String>>,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    let q = truncate_q(query.get("q").map(String::as_str).unwrap_or("").trim());
    let filter = parse_filter(query.get("filter").map(String::as_str));
    let found = if q.is_empty() {
        None
    } else {
        state.0.twitch.search(&q).await.ok()
    };
    let proxy = |url: &str| twitch_image(&state.0, url);
    let row = found
        .map(|found| twitch_row(&q, filter, &found, &proxy))
        .unwrap_or_default();
    Html(row.into_string()).into_response()
}

/// The fragment view of a search error: an error box htmx can swap in.
fn fragment_error() -> Response {
    Html(
        html! {
            div class="error" { "Search is temporarily unavailable. Please try again in a minute." }
        }
        .into_string(),
    )
    .into_response()
}
