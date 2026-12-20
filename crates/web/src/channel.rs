//! The server-rendered channel page: the full page and the layout-free
//! load-more fragment, both built on the extractor's public `channel` and
//! `channel_next` core.

use std::collections::HashMap;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse, Response};
use extractor::ExtractError;
use extractor::Extractor;
use maud::{Markup, html};
use model::channel::Channel;
use model::search::ContentItem;

use api::valid_channel_id;
use api::{ApiState, WebSession, WebSessionRejection, is_subscribed};

use crate::card::item_card;
use crate::channel_tabs::{
    MAX_TAB_DATA, TabKind, tab_cards, tab_data, tab_nav, tab_results, tab_unavailable,
};
use crate::layout::{SessionView, layout};
use crate::search::stream_card;
use crate::urlenc::url_encode;

/// The maximum length of a shown channel description: everything beyond is
/// dropped (no client-side truncation).
const MAX_DESCRIPTION_CHARS: usize = 600;

/// The first [`MAX_DESCRIPTION_CHARS`] characters of a description.
pub fn truncate_description(description: &str) -> String {
    description.chars().take(MAX_DESCRIPTION_CHARS).collect()
}

/// Whether a content item is a live stream: the model's only live signal is
/// an unknown duration.
fn is_live(item: &ContentItem) -> bool {
    matches!(item, ContentItem::Stream(stream) if stream.duration < 0)
}

/// The feed cards of one uploads page: the stream items only, the live ones
/// pinned first and the rest in the order the extractor returned them.
pub fn upload_cards(items: &[ContentItem]) -> Vec<Markup> {
    let (live, rest): (Vec<&ContentItem>, Vec<&ContentItem>) =
        items.iter().partition(|&item| is_live(item));
    let mut cards = Vec::with_capacity(live.len() + rest.len());
    for item in live.iter().chain(rest.iter()) {
        if let ContentItem::Stream(stream) = item {
            cards.push(item_card(&stream_card(stream)));
        }
    }
    cards
}

/// The load-more control: a plain button the layout's htmx swaps in place
/// with the next fragment.
pub fn load_more(id: &str, token: &str) -> Markup {
    let url = format!("/ui/channel/{id}/more?page={}", url_encode(token));
    html! {
        button hx-get=(url) hx-target="this" hx-swap="outerHTML" type="button" class="load-more" {
            "Load more"
        }
    }
}

/// The header block of the channel page: the banner and avatar (both only
/// when [`safe_href`] accepts their URL), the name with the verified mark,
/// the subscriber count, the truncated description, and the action slot
/// with the subscribe or unsubscribe control of the page.
pub fn channel_header(channel: &Channel, actions: &Markup) -> Markup {
    let banner: Option<Markup> = channel
        .banner_url
        .as_deref()
        .and_then(crate::card::image_src)
        .map(|src| {
            html! {
                img class="channel-banner" src=(src) alt="" width="1600" height="900" ;
            }
        });
    let avatar: Option<Markup> = channel
        .avatar_url
        .as_deref()
        .and_then(crate::card::image_src)
        .map(|src| {
            html! {
                img class="channel-avatar" src=(src) alt="" width="80" height="80" ;
            }
        });
    let verified: Markup = if channel.verified {
        html! {
            span class="card-verified" title="Verified" { "✔" }
        }
    } else {
        html! {}
    };
    let subscribers: Option<Markup> = (channel.subscriber_count > 0).then(|| {
        html! {
            span class="channel-subscribers" {
                (crate::format::format_count(channel.subscriber_count as u64)) " subscribers"
            }
        }
    });
    let description: Option<Markup> = channel
        .description
        .as_deref()
        .filter(|description| !description.is_empty())
        .map(|description| {
            html! {
                div class="channel-desc" { (truncate_description(description)) }
            }
        });
    html! {
        header class="channel-header" {
            @if let Some(banner) = banner {
                (banner)
            }
            @if let Some(avatar) = avatar {
                (avatar)
            }
            h1 class="channel-name" {
                (channel.name.clone().unwrap_or_default())
                (verified)
            }
            @if let Some(subscribers) = subscribers {
                (subscribers)
            }
            @if let Some(description) = description {
                (description)
            }
            div class="channel-actions" { (actions) }
        }
    }
}

/// The body of the full channel page: the header block (with the action
/// slot), the uploads grid and, when a further page exists, the load-more
/// control.
pub fn channel_body(
    channel: &Channel,
    id: &str,
    cards: &[Markup],
    nextpage: Option<&str>,
    actions: &Markup,
) -> Markup {
    html! {
        (channel_header(channel, actions))
        (tab_nav(id, channel, TabKind::Videos))
        div class="results" {
            @for card in cards { (card) }
        }
        @if let Some(token) = nextpage {
            (load_more(id, token))
        }
    }
}

/// The body of a channel page showing the section `tab` (ux-4): the
/// header, the section pills and the section's first page.
async fn section_body<E>(
    state: &ApiState<E>,
    channel: &Channel,
    id: &str,
    (tab, data): (TabKind, &str),
    actions: &Markup,
) -> Markup
where
    E: Extractor + Send + Sync + 'static,
{
    let content = match Box::pin(state.extractor.channel_tab(data, None)).await {
        Ok(page) => tab_results(
            id,
            tab,
            data,
            &tab_cards(&page.content),
            page.nextpage.as_deref(),
        ),
        Err(_) => tab_unavailable(),
    };
    html! {
        (channel_header(channel, actions))
        (tab_nav(id, channel, tab))
        (content)
    }
}

/// The body of the load-more fragment: the cards of one uploads page and,
/// when a further page exists, the next load-more control.
pub fn fragment_body(id: &str, cards: &[Markup], nextpage: Option<&str>) -> Markup {
    html! {
        div class="results" {
            @for card in cards { (card) }
        }
        @if let Some(token) = nextpage {
            (load_more(id, token))
        }
    }
}

/// A friendly channel error inside the layout shell, without internals.
fn error_page(
    status: StatusCode,
    title: &str,
    message: &str,
    session: Option<&SessionView>,
) -> Response {
    let body = html! {
        h1 { (title) }
        p { (message) }
    };
    (
        status,
        Html(layout("Channel", session, "", body).into_string()),
    )
        .into_response()
}

/// The fragment view of a channel error: an error box htmx can swap in.
fn fragment_error() -> Response {
    Html(
        html! {
            div class="error" { "Channel is temporarily unavailable. Please try again in a minute." }
        }
        .into_string(),
    )
        .into_response()
}

/// The action slot of the channel header: the subscribe or unsubscribe
/// form when the session is signed in and its subscription state is known,
/// the sign-in link for anonymous visitors, and empty without an account
/// database or when the state could not be looked up.
async fn page_actions<E>(
    state: &ApiState<E>,
    session: &Result<WebSession, WebSessionRejection>,
    id: &str,
) -> Markup
where
    E: Extractor + Send + Sync + 'static,
{
    let Some(db) = &state.db else {
        return html! {};
    };
    let Ok(session) = session else {
        return crate::subscriptions::channel_actions(true, None, id, None);
    };
    let view = SessionView::from_session(session);
    let Some((user, _)) = db.session_user(&session.token_hash).await.ok().flatten() else {
        return html! {};
    };
    let subscribed = is_subscribed(db, user.id, id).await.ok();
    crate::subscriptions::channel_actions(true, Some(&view), id, subscribed)
}

/// `GET /ui/channel/<id>[?tab=shorts|live|playlists]`: the full channel
/// page, the uploads or the named section. An invalid ID is a friendly 400,
/// a missing channel a friendly 404 and any other extractor failure a
/// friendly 502, none with internals.
pub async fn channel_page<E>(
    state: State<ApiState<E>>,
    session: Result<WebSession, WebSessionRejection>,
    Path(id): Path<String>,
    query: Query<HashMap<String, String>>,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    let view = session.as_ref().ok().map(SessionView::from_session);
    if !valid_channel_id(&id) {
        return error_page(
            StatusCode::BAD_REQUEST,
            "Invalid channel ID",
            "Channel IDs start with “UC” followed by 22 characters.",
            view.as_ref(),
        );
    }
    match state.0.extractor.channel(&id).await {
        Ok(channel) => {
            let cards = upload_cards(&channel.related_streams);
            let title = channel.name.clone().unwrap_or_else(|| id.clone());
            let actions = page_actions(&state.0, &session, &id).await;
            let tab = TabKind::parse(query.get("tab").map(String::as_str));
            let body = match tab_data(&channel, tab).filter(|_| tab != TabKind::Videos) {
                Some(data) => {
                    Box::pin(section_body(&state.0, &channel, &id, (tab, data), &actions)).await
                }
                None => channel_body(&channel, &id, &cards, channel.nextpage.as_deref(), &actions),
            };
            Html(layout(&title, view.as_ref(), "", body).into_string()).into_response()
        }
        Err(ExtractError::NotFound) => error_page(
            StatusCode::NOT_FOUND,
            "Channel not found",
            "The channel does not exist or is unavailable.",
            view.as_ref(),
        ),
        Err(_) => error_page(
            StatusCode::BAD_GATEWAY,
            "Channel is temporarily unavailable",
            "The extractor could not answer. Please try again in a minute.",
            view.as_ref(),
        ),
    }
}

/// `GET /ui/channel/<id>/more?page=<token>`: the load-more fragment of one
/// uploads page. The `page` parameter carries the extractor's opaque
/// next-page token, and errors render as a swappable fragment (200 with an
/// error box) instead of a full page.
pub async fn channel_more<E>(
    state: State<ApiState<E>>,
    Path(id): Path<String>,
    query: Query<HashMap<String, String>>,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    let page = query
        .get("page")
        .map(String::as_str)
        .unwrap_or("")
        .to_string();
    if !valid_channel_id(&id) || page.is_empty() {
        return fragment_error();
    }
    let tab = TabKind::parse(query.get("tab").map(String::as_str));
    if tab != TabKind::Videos {
        let data = query.get("data").map(String::as_str).unwrap_or("");
        if data.is_empty() || data.len() > MAX_TAB_DATA {
            return fragment_error();
        }
        return match Box::pin(state.0.extractor.channel_tab(data, Some(&page))).await {
            Ok(result) => Html(
                tab_results(
                    &id,
                    tab,
                    data,
                    &tab_cards(&result.content),
                    result.nextpage.as_deref(),
                )
                .into_string(),
            )
            .into_response(),
            Err(_) => fragment_error(),
        };
    }
    match state.0.extractor.channel_next(&id, &page).await {
        Ok(result) => {
            let cards = upload_cards(&result.related_streams);
            Html(fragment_body(&id, &cards, result.nextpage.as_deref()).into_string())
                .into_response()
        }
        Err(_) => fragment_error(),
    }
}
