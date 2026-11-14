//! The subscription feed page: the logged-in user's feed, live streams first
//! and the rest newest-first, with an optional "group by channel" view. The
//! items come from the same core as the JSON `/feed` endpoint.

use std::collections::HashMap;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse, Response};
use extractor::Extractor;
use maud::{Markup, html};
use model::StreamItem;

use api::{ApiState, WebSession, WebSessionRejection};

use crate::card::{item_card, safe_href};
use crate::layout::{SessionView, layout};
use crate::search::stream_card;

pub use crate::feed_group::group_by_channel;

/// The items per feed page.
const PAGE_SIZE: usize = 60;
/// The maximum items of the grouped feed page.
const GROUPED_LIMIT: usize = 300;
/// The maximum load-more offset.
const MAX_OFFSET: usize = 10_000;

/// The feed items live-first: the live streams keep the core order at the
/// top, then the known uploads newest-first, then the unknown dates.
pub fn order_feed(items: Vec<StreamItem>) -> Vec<StreamItem> {
    let (mut live, mut uploaded): (Vec<StreamItem>, Vec<StreamItem>) =
        items.into_iter().partition(|item| item.duration < 0);
    uploaded.sort_by_key(|item| (item.uploaded < 0, std::cmp::Reverse(item.uploaded)));
    live.extend(uploaded);
    live
}

/// The toggle pair between the flat and the grouped view.
fn toggle_pair(group: bool) -> Markup {
    html! {
        div class="feed-toggle" {
            @if group {
                a href="/ui/feed" { "Newest first" }
                a class="active" href="/ui/feed?group=channel" { "Group by channel" }
            } @else {
                a class="active" href="/ui/feed" { "Newest first" }
                a href="/ui/feed?group=channel" { "Group by channel" }
            }
        }
    }
}

/// The load-more control of the next feed page.
fn load_more(offset: usize) -> Markup {
    let url = format!("/ui/feed/more?offset={offset}");
    html! {
        button hx-get=(url) hx-target="this" hx-swap="outerHTML" type="button" class="load-more" {
            "Load more"
        }
    }
}

/// The body of the feed page: the toggle pair, the cards or the channel
/// groups, and the load-more control when a next page exists.
pub fn feed_body(items: Vec<StreamItem>, group: bool) -> Markup {
    if items.is_empty() {
        return html! {
            div class="feed" {
                p class="feed-empty" { "You are not subscribed to any channel yet."
                    a href="/ui/search" { "Search for channels" }
                }
            }
        };
    }
    let ordered = order_feed(items);
    if group {
        let limited: Vec<StreamItem> = ordered.into_iter().take(GROUPED_LIMIT).collect();
        let groups = group_by_channel(&limited);
        return html! {
            div class="feed" {
                (toggle_pair(true))
                @for group_ in groups {
                    h2 class="feed-group" {
                        a href=(safe_href(&group_.channel_url).unwrap_or("")) { (group_.channel_name) }
                    }
                    div class="results" {
                        @for card in &group_.cards { (card) }
                    }
                }
            }
        };
    }
    let cards: Vec<Markup> = ordered
        .iter()
        .take(PAGE_SIZE)
        .map(|item| item_card(&stream_card(item)))
        .collect();
    html! {
        div class="feed" {
            (toggle_pair(false))
            div class="results" {
                @for card in cards { (card) }
            }
            @if ordered.len() > PAGE_SIZE {
                (load_more(PAGE_SIZE))
            }
        }
    }
}

/// The body of the load-more fragment: the next page of cards and the next
/// load-more control while more items remain.
pub fn feed_fragment(ordered: &[StreamItem], offset: usize) -> Markup {
    if offset >= ordered.len() {
        return html! {
            div class="results" { }
        };
    }
    let end = (offset + PAGE_SIZE).min(ordered.len());
    let cards: Vec<Markup> = ordered[offset..end]
        .iter()
        .map(|item| item_card(&stream_card(item)))
        .collect();
    html! {
        div class="results" {
            @for card in cards { (card) }
        }
        @if offset + PAGE_SIZE < ordered.len() {
            (load_more(offset + PAGE_SIZE))
        }
    }
}

/// The offset of a load-more request: integers only, clamped to
/// `0..=MAX_OFFSET`, anything else is the first page.
fn clamp_offset(raw: Option<&str>) -> usize {
    let Some(raw) = raw else {
        return 0;
    };
    raw.parse::<usize>().unwrap_or(0).min(MAX_OFFSET)
}

/// The fragment shown to a signed-out visitor: an error box with a sign-in
/// link, swappable by htmx.
fn login_fragment() -> Response {
    Html(
        html! {
            div class="error" {
                "Please " a href="/ui/login?next=/ui/feed" { "sign in" } " to see your feed."
            }
        }
        .into_string(),
    )
    .into_response()
}

/// A friendly feed error inside the layout shell, without internals.
fn feed_error_page(session: Option<&SessionView>) -> Response {
    let body = html! {
        h1 { "Feed is temporarily unavailable" }
        p { "The extractor could not answer. Please try again in a minute." }
    };
    (
        StatusCode::BAD_GATEWAY,
        Html(layout("Feed", session, "", body).into_string()),
    )
        .into_response()
}

/// `GET /ui/feed`: the feed of the signed-in user, flat or grouped by
/// channel with `?group=channel`. Unsigned visitors are sent to the sign-in
/// page, and instances without an account database get the same 404 as the
/// other account features.
pub async fn feed_page<E>(
    state: State<ApiState<E>>,
    session: Result<WebSession, WebSessionRejection>,
    query: Query<HashMap<String, String>>,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    let session = match session {
        Ok(session) => session,
        Err(WebSessionRejection::NotEnabled) => {
            return WebSessionRejection::NotEnabled.into_response();
        }
        Err(WebSessionRejection::Unauthorized) => {
            return crate::pages::redirect("/ui/login?next=/ui/feed");
        }
    };
    let group = query.get("group").is_some_and(|value| value == "channel");
    let Some(db) = &state.db else {
        return (
            StatusCode::NOT_FOUND,
            Html(
                layout(
                    "Feed",
                    Some(&SessionView::from_session(&session)),
                    "",
                    html! { h1 { "Feed" } p { "Accounts are not enabled on this instance." } },
                )
                .into_string(),
            ),
        )
            .into_response();
    };
    let Ok(Some((user, _))) = db.session_user(&session.token_hash).await else {
        return crate::pages::redirect("/ui/login?next=/ui/feed");
    };
    match api::subscription_ids(db, &user).await {
        Ok(ids) => {
            let items = api::authenticated_feed_items(&state, db, ids).await;
            let view = SessionView::from_session(&session);
            Html(layout("Feed", Some(&view), "", feed_body(items, group)).into_string())
                .into_response()
        }
        Err(_) => feed_error_page(Some(&SessionView::from_session(&session))),
    }
}

/// `GET /ui/feed/more?offset=<n>`: the load-more fragment of the flat feed.
/// Errors render as a swappable fragment (200 with an error box) instead of
/// a full page.
pub async fn feed_more<E>(
    state: State<ApiState<E>>,
    session: Result<WebSession, WebSessionRejection>,
    query: Query<HashMap<String, String>>,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    let session = match session {
        Ok(session) => session,
        Err(_) => return login_fragment(),
    };
    let Some(db) = &state.db else {
        return Html(
            html! {
                div class="error" { "Accounts are not enabled on this instance." }
            }
            .into_string(),
        )
        .into_response();
    };
    let Ok(Some((user, _))) = db.session_user(&session.token_hash).await else {
        return login_fragment();
    };
    let Ok(ids) = api::subscription_ids(db, &user).await else {
        return Html(html! {
            div class="error" { "Feed is temporarily unavailable. Please try again in a minute." }
        }
        .into_string())
        .into_response();
    };
    let items = api::authenticated_feed_items(&state, db, ids).await;
    let ordered = order_feed(items);
    let offset = clamp_offset(query.get("offset").map(String::as_str));
    Html(feed_fragment(&ordered, offset).into_string()).into_response()
}
