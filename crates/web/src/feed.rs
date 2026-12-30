//! The subscription feed page: the logged-in user's feed, live streams first
//! and the rest newest-first, with an optional "group by channel" view and
//! the opt-in "hide watched" and "new since last visit" filters. The items
//! come from the same core as the JSON `/feed` endpoint.

use std::collections::HashMap;
use std::collections::HashSet;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse, Response};
use extractor::Extractor;
use maud::{Markup, html};
use model::StreamItem;

use api::{ApiState, WebSession, WebSessionRejection};

use crate::card::{CardItem, ItemKind, item_card, safe_href};
use crate::feed_filter::{
    FeedFilters, SinceRequest, apply_filters, feed_header, feed_url, hide_watched_requested,
    item_video_id, load_more, since_requested, source_requested, subscription_group_requested,
};
use crate::layout::{SessionView, layout};
use crate::search::stream_card;

pub use crate::feed_group::group_by_channel;

/// The items per feed page.
const PAGE_SIZE: usize = 60;
/// The maximum items of the grouped feed page.
const GROUPED_LIMIT: usize = 300;
/// The maximum load-more offset.
const MAX_OFFSET: usize = 10_000;
/// The most Twitch broadcasts the feed reads (twitch-feed-1).
const TWITCH_LIMIT: u32 = 300;

/// The card of a feed item: a Twitch broadcast (twitch-feed-1) links to
/// its VOD or channel page as its item says, everything else is a YouTube
/// card.
pub fn feed_card(item: &StreamItem) -> CardItem {
    let mut card = stream_card(item);
    let Some(channel) = item
        .uploader_url
        .as_deref()
        .filter(|url| url.starts_with("/ui/tw/"))
    else {
        return card;
    };
    card.url = item.url.clone().unwrap_or_default();
    card.channel_url = Some(channel.to_owned());
    card.duration_secs = u64::try_from(item.duration).ok().filter(|secs| *secs > 0);
    if card.kind == ItemKind::Live {
        card.live_viewers = card.views.take();
    }
    card.published_text =
        time::OffsetDateTime::from_unix_timestamp_nanos(i128::from(item.uploaded) * 1_000_000)
            .ok()
            .filter(|_| item.uploaded > 0)
            .map(|then| crate::format::time_ago(then, time::OffsetDateTime::now_utc()));
    card
}

/// The feed's items for `filters.source` (twitch-feed-1): the YouTube
/// uploads of `ids` (a subscription group already narrowed them) and the
/// stored broadcasts of the user's Twitch follows. Subscription groups
/// hold YouTube channels, so a group's feed has no Twitch part.
async fn source_items<E>(
    state: &ApiState<E>,
    user_id: uuid::Uuid,
    ids: Vec<String>,
    filters: &FeedFilters,
) -> Vec<StreamItem>
where
    E: Extractor + Send + Sync + 'static,
{
    let Some(db) = &state.db else {
        return Vec::new();
    };
    let mut items = if filters.source.youtube() {
        Box::pin(api::authenticated_feed_items(state, db, ids)).await
    } else {
        Vec::new()
    };
    mark_youtube_live(state, &mut items).await;
    if filters.source.twitch() && filters.subscription_group.is_none() {
        items.extend(api::twitch_feed_items(state, db, user_id, TWITCH_LIMIT).await);
    }
    items
}

/// The feed items live-first: the live streams keep the core order at the
/// top, then the known uploads newest-first, then the unknown dates.
pub fn order_feed(items: Vec<StreamItem>) -> Vec<StreamItem> {
    let (mut live, mut uploaded): (Vec<StreamItem>, Vec<StreamItem>) =
        items.into_iter().partition(|item| item.duration < 0);
    uploaded.sort_by_key(|item| (item.uploaded < 0, std::cmp::Reverse(item.uploaded)));
    live.extend(uploaded);
    live
}

/// The body of the feed page: the header, the cards or the channel groups,
/// and the load-more control when a next page exists.
pub fn feed_body(
    items: Vec<StreamItem>,
    group: bool,
    filters: &FeedFilters,
    no_previous_visit: bool,
) -> Markup {
    if items.is_empty() {
        if filters.is_active() {
            return html! {
                div class="feed" {
                    (feed_header(group, filters, no_previous_visit))
                    p class="feed-empty" { "Nothing to show with these filters."
                        a href=(feed_url(group, &FeedFilters { pin_view: filters.pin_view, ..FeedFilters::default() })) { "Show all videos" }
                    }
                }
            };
        }
        return html! {
            div class="feed" {
                p class="feed-empty" { "You are not subscribed to any channel yet. "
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
                (feed_header(group, filters, no_previous_visit))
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
        .map(|item| item_card(&feed_card(item)))
        .collect();
    html! {
        div class="feed" {
            (feed_header(group, filters, no_previous_visit))
            div class="results" {
                @for card in cards { (card) }
            }
            @if ordered.len() > PAGE_SIZE {
                (load_more(PAGE_SIZE, filters))
            }
        }
    }
}

/// The "Live now" strip atop the feed page: the followed Twitch channels
/// and subscribed YouTube channels that are live right now, each linking to
/// its watch page. Empty markup while nothing is live, so the section is
/// simply absent.
pub fn live_strip(rows: &[api::TwitchLiveRow], youtube: &[api::YoutubeLiveRow]) -> Markup {
    if rows.is_empty() && youtube.is_empty() {
        return html! {};
    }
    html! {
        section class="live-now" {
            h2 class="live-now-head" { "Live now" }
            ul class="live-now-list" {
                @for row in rows {
                    li class="live-now-row" {
                        a class="live-now-name" href=(format!("/ui/tw/{}", row.login)) { (row.login) }
                        span class="live-now-title" { (row.title) }
                        span class="live-now-viewers" { (format!("{} viewers", row.viewers)) }
                    }
                }
                @for row in youtube {
                    li class="live-now-row" {
                        a class="live-now-name" href=(format!("/watch?v={}", row.video_id)) {
                            (row.name.as_deref().unwrap_or(&row.channel_id))
                        }
                        span class="live-now-title" { (row.title.as_deref().unwrap_or("")) }
                        @if let Some(viewers) = row.viewers {
                            span class="live-now-viewers" { (format!("{viewers} watching")) }
                        }
                    }
                }
            }
        }
    }
}

/// The YouTube video id of a feed item's `/watch?v=` url.
fn watch_id(item: &StreamItem) -> Option<&str> {
    let rest = item.url.as_deref()?.strip_prefix("/watch?v=")?;
    Some(rest.split('&').next().unwrap_or(rest))
}

/// Marks the feed items that are live right now on YouTube (lib-6's
/// `youtube_live`) so their cards show LIVE; best-effort, a failed lookup
/// leaves the items as they are.
pub async fn mark_youtube_live<E>(state: &ApiState<E>, items: &mut [StreamItem]) {
    let ids: Vec<String> = items
        .iter()
        .filter_map(watch_id)
        .map(str::to_owned)
        .collect();
    let Some(db) = &state.db else {
        return;
    };
    let Ok(live) = db.youtube_live_by_video(&ids).await else {
        return;
    };
    for item in items.iter_mut() {
        if watch_id(item).is_some_and(|id| live.contains_key(id)) {
            item.is_live = true;
            item.duration = -1;
        }
    }
}

/// The body of the load-more fragment: the next page of cards and the next
/// load-more control while more items remain.
pub fn feed_fragment(ordered: &[StreamItem], offset: usize, filters: &FeedFilters) -> Markup {
    if offset >= ordered.len() {
        return html! {
            div class="results" { }
        };
    }
    let end = (offset + PAGE_SIZE).min(ordered.len());
    let cards: Vec<Markup> = ordered[offset..end]
        .iter()
        .map(|item| item_card(&feed_card(item)))
        .collect();
    html! {
        div class="results" {
            @for card in cards { (card) }
        }
        @if offset + PAGE_SIZE < ordered.len() {
            (load_more(offset + PAGE_SIZE, filters))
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

/// The swappable feed error fragment for load-more requests.
fn fragment_error() -> Response {
    Html(
        html! {
            div class="error" { "Feed is temporarily unavailable. Please try again in a minute." }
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
/// channel with `?group=channel`, with the opt-in filters `?hide_watched=1`
/// and `?since=last` or `?since=<unix seconds>`. A plain request without a
/// `since` param records the visit for the next "new since last visit".
/// Unsigned visitors are sent to the sign-in page, and instances without an
/// account database get the same 404 as the other account features.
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
        Err(WebSessionRejection::NotEnabled) => return crate::pages::not_enabled_page(),
        Err(WebSessionRejection::Unauthorized) => {
            return crate::pages::redirect("/ui/login?next=/ui/feed");
        }
    };
    let group = query.get("group").is_some_and(|value| value == "channel");
    let Some(db) = &state.db else {
        return crate::pages::not_enabled_page();
    };
    // The user's feed defaults (prefs-2): a bare `/ui/feed` goes to the
    // preferred view; every other request says what it wants.
    let prefs = &session.prefs;
    let pin_view = prefs.feed_hide_watched || prefs.feed_view == api::FeedView::Channel;
    if pin_view && query.is_empty() {
        let preferred = FeedFilters {
            hide_watched: prefs.feed_hide_watched,
            pin_view,
            ..FeedFilters::default()
        };
        return crate::pages::redirect(&feed_url(
            prefs.feed_view == api::FeedView::Channel,
            &preferred,
        ));
    }
    let Ok(Some((user, _))) = db.session_user(&session.token_hash).await else {
        return crate::pages::redirect("/ui/login?next=/ui/feed");
    };
    // The user's subscription groups: the chooser above the feed, and the
    // requested one (if it is theirs) narrows the channels.
    let groups = api::user_groups(&state, user.id).await.unwrap_or_default();
    let selected = subscription_group_requested(&query)
        .and_then(|id| groups.iter().find(|group| group.id == id))
        .cloned();
    let mut filters = FeedFilters {
        hide_watched: hide_watched_requested(&query),
        since: None,
        subscription_group: selected.as_ref().map(|group| group.id),
        source: source_requested(&query),
        pin_view,
    };
    let mut no_previous_visit = false;
    match since_requested(&query) {
        Some(SinceRequest::Last) => match api::feed_seen_at(db, &user).await {
            Ok(Some(seen)) => filters.since = Some(seen.unix_timestamp()),
            Ok(None) => no_previous_visit = true,
            Err(_) => {}
        },
        Some(SinceRequest::Seconds(seconds)) => filters.since = Some(seconds),
        None => {}
    }
    match api::subscription_ids(db, &user).await {
        Ok(ids) => {
            let ids = crate::sub_groups::restrict_to_group(ids, selected.as_ref());
            let items = Box::pin(source_items(&state, user.id, ids, &filters)).await;
            let watched = if filters.hide_watched {
                // Only the feed's own ids are looked up, never the whole history.
                let video_ids: Vec<String> = items.iter().filter_map(item_video_id).collect();
                match api::watched_video_ids(db, &user, &video_ids).await {
                    Ok(watched) => watched,
                    Err(_) => return feed_error_page(Some(&SessionView::from_session(&session))),
                }
            } else {
                HashSet::new()
            };
            let items = apply_filters(items, &filters, &watched);
            let view = SessionView::from_session(&session);
            if should_touch_feed_seen(&filters) {
                // The visit record is best-effort: the page is served even
                // when it cannot be written.
                let _ = api::touch_feed_seen(db, &user).await;
            }
            // Best-effort like the visit record: a lookup failure just means
            // no strip.
            let live = if filters.source.twitch() {
                api::twitch_live_for_user(db.pool(), user.id)
                    .await
                    .unwrap_or_default()
            } else {
                Vec::new()
            };
            let youtube_live = if filters.source.youtube() {
                db.youtube_live_for_user(user.id).await.unwrap_or_default()
            } else {
                Vec::new()
            };
            Html(
                layout(
                    "Feed",
                    Some(&view),
                    "",
                    html! {
                        (live_strip(&live, &youtube_live))
                        (crate::sub_groups::feed_group_bar(&groups, group, &filters))
                        (feed_body(items, group, &filters, no_previous_visit))
                    },
                )
                .into_string(),
            )
            .into_response()
        }
        Err(_) => feed_error_page(Some(&SessionView::from_session(&session))),
    }
}

/// `GET /ui/feed/more?offset=<n>`: the load-more fragment of the flat feed;
/// the active filter params carry into the link, so every loaded page keeps
/// the same filter. Never records a visit. Errors render as a swappable
/// fragment (200 with an error box) instead of a full page.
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
        Err(WebSessionRejection::NotEnabled) => return crate::pages::not_enabled_page(),
        Err(_) => return login_fragment(),
    };
    let Some(db) = &state.db else {
        return crate::pages::not_enabled_page();
    };
    let Ok(Some((user, _))) = db.session_user(&session.token_hash).await else {
        return login_fragment();
    };
    let Ok(ids) = api::subscription_ids(db, &user).await else {
        return fragment_error();
    };
    let selected = match subscription_group_requested(&query) {
        Some(id) => api::user_group(&state, user.id, id).await.ok(),
        None => None,
    };
    let filters = FeedFilters {
        hide_watched: hide_watched_requested(&query),
        since: match since_requested(&query) {
            Some(SinceRequest::Seconds(seconds)) => Some(seconds),
            _ => None,
        },
        subscription_group: selected.as_ref().map(|group| group.id),
        source: source_requested(&query),
        pin_view: false,
    };
    let ids = crate::sub_groups::restrict_to_group(ids, selected.as_ref());
    let items = Box::pin(source_items(&state, user.id, ids, &filters)).await;
    let watched = if filters.hide_watched {
        let video_ids: Vec<String> = items.iter().filter_map(item_video_id).collect();
        match api::watched_video_ids(db, &user, &video_ids).await {
            Ok(watched) => watched,
            Err(_) => return fragment_error(),
        }
    } else {
        HashSet::new()
    };
    let ordered = order_feed(apply_filters(items, &filters, &watched));
    let offset = clamp_offset(query.get("offset").map(String::as_str));
    Html(feed_fragment(&ordered, offset, &filters).into_string()).into_response()
}

/// Whether the feed visit should be recorded as "seen now": whenever the
/// `since` filter is absent, even when "hide watched" is active — but not
/// for one subscription group's feed or one service's, which show only
/// part of it.
pub(crate) fn should_touch_feed_seen(filters: &FeedFilters) -> bool {
    filters.since.is_none()
        && filters.subscription_group.is_none()
        && filters.source == crate::feed_filter::FeedSource::All
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn touches_when_since_absent_even_with_hide_watched() {
        let filters = FeedFilters {
            source: crate::feed_filter::FeedSource::All,
            hide_watched: true,
            since: None,
            subscription_group: None,
            pin_view: false,
        };
        assert!(should_touch_feed_seen(&filters));
    }

    #[test]
    fn no_touch_when_since_present() {
        let filters = FeedFilters {
            source: crate::feed_filter::FeedSource::All,
            hide_watched: false,
            since: Some(123),
            subscription_group: None,
            pin_view: false,
        };
        assert!(!should_touch_feed_seen(&filters));
    }

    #[test]
    fn no_touch_for_one_services_feed() {
        let filters = FeedFilters {
            source: crate::feed_filter::FeedSource::Twitch,
            ..FeedFilters::default()
        };
        assert!(!should_touch_feed_seen(&filters));
    }

    #[test]
    fn no_touch_for_one_groups_feed() {
        let filters = FeedFilters {
            subscription_group: Some(uuid::Uuid::nil()),
            ..FeedFilters::default()
        };
        assert!(!should_touch_feed_seen(&filters));
    }
}
