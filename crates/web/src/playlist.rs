//! The server-rendered playlist page: the full page and the layout-free
//! load-more fragment, both built on the extractor's public `playlist` and
//! `playlist_next` core.

use std::collections::HashMap;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse, Response};
use extractor::ExtractError;
use extractor::Extractor;
use maud::{Markup, html};
use model::StreamItem;
use model::playlist::Playlist;
use model::search::ContentItem;

use api::{ApiState, WebSession, WebSessionRejection, playlist_remember};

use crate::card::{item_card, safe_href};
use crate::channel::truncate_description;
use crate::layout::{SessionView, layout};
use crate::search::stream_card;
use crate::urlenc::{url_decode, url_encode};

/// The `v` query parameter of a stream URL, percent-decoded.
pub(crate) fn v_param(stream: &StreamItem) -> Option<String> {
    let query = stream.url.as_deref()?.split_once('?')?.1;
    for pair in query.split('&') {
        let Some((name, value)) = pair.split_once('=') else {
            continue;
        };
        if name == "v" {
            return Some(url_decode(value));
        }
    }
    None
}

/// The last non-empty path segment of a URL, when there is one.
fn last_segment(url: &Option<String>) -> Option<String> {
    url.as_deref()?
        .split('/')
        .rev()
        .find(|segment| !segment.is_empty())
        .map(ToString::to_string)
}

/// The playlist card of one stream item: the search card with the watch link
/// carrying the `list` parameter of its playlist.
fn playlist_stream_card(stream: &StreamItem, playlist_id: &str) -> Markup {
    let mut card = stream_card(stream);
    if let Some(id) = v_param(stream) {
        card.url = format!(
            "/ui/watch?v={}&list={}",
            url_encode(&id),
            url_encode(playlist_id)
        );
    }
    item_card(&card)
}

/// The cards of one playlist page: the stream items only, in the order the
/// extractor returned them.
pub fn playlist_cards(items: &[ContentItem], playlist_id: &str) -> Vec<Markup> {
    let mut cards = Vec::new();
    for item in items {
        if let ContentItem::Stream(stream) = item {
            cards.push(playlist_stream_card(stream, playlist_id));
        }
    }
    cards
}

/// The load-more control: a plain button the layout's htmx swaps in place
/// with the next fragment.
pub fn load_more(id: &str, token: &str) -> Markup {
    let url = format!("/ui/playlist/{id}/more?page={}", url_encode(token));
    html! {
        button hx-get=(url) hx-target="this" hx-swap="outerHTML" type="button" class="load-more" {
            "Load more"
        }
    }
}

/// The header block of the playlist page: the thumbnail (only when
/// [`safe_href`] accepts its URL), the name, the uploader linked to their
/// channel page when the model carries both, the video count, the truncated
/// description, and the empty slot for the playlist actions.
pub fn playlist_header(playlist: &Playlist, id: &str) -> Markup {
    let thumbnail: Option<Markup> = playlist
        .thumbnail_url
        .as_deref()
        .and_then(crate::card::image_src)
        .map(|src| {
            html! {
                img class="playlist-thumbnail" src=(src) alt="" width="640" height="360" ;
            }
        });
    let uploader: Option<Markup> = playlist.uploader.as_deref().map(|name| {
        let href = last_segment(&playlist.uploader_url)
            .map(|channel_id| format!("/ui/channel/{channel_id}"))
            .and_then(|href| safe_href(&href).map(ToOwned::to_owned));
        match href {
            Some(href) => html! {
                a class="playlist-uploader" href=(href) { (name.to_string()) }
            },
            None => html! {
                span class="playlist-uploader" { (name.to_string()) }
            },
        }
    });
    let videos: Option<Markup> = (playlist.videos > 0).then(|| {
        html! {
            span class="playlist-count" {
                (crate::format::format_count_noun(playlist.videos as u64, "video", "videos"))
            }
        }
    });
    let description: Option<Markup> = playlist
        .description
        .as_deref()
        .filter(|description| !description.is_empty())
        .map(|description| {
            html! {
                div class="playlist-desc" { (truncate_description(description)) }
            }
        });
    // "Play all" (ux-3): the first video, with the playlist as its queue.
    let play_all: Option<String> = playlist
        .related_streams
        .iter()
        .find_map(|item| match item {
            ContentItem::Stream(stream) => v_param(stream),
            _ => None,
        })
        .map(|first| format!("/ui/watch?v={}&list={}", url_encode(&first), url_encode(id)));
    html! {
        header class="playlist-header" {
            @if let Some(thumbnail) = thumbnail {
                (thumbnail)
            }
            h1 class="playlist-title" {
                (playlist.name.clone().unwrap_or_else(|| id.to_string()))
            }
            @if let Some(uploader) = uploader {
                (uploader)
            }
            @if let Some(videos) = videos {
                (videos)
            }
            @if let Some(description) = description {
                (description)
            }
            @if let Some(href) = &play_all {
                p class="playlist-play" {
                    a class="button-primary" href=(href) { "▶ Play all" }
                }
            }
            div class="playlist-actions" { }
        }
    }
}

/// The body of the full playlist page: the header block, the items grid and,
/// when a further page exists, the load-more control.
pub fn playlist_body(
    playlist: &Playlist,
    id: &str,
    cards: &[Markup],
    nextpage: Option<&str>,
    prefs: Option<&Markup>,
) -> Markup {
    html! {
        (playlist_header(playlist, id))
        @if let Some(prefs) = prefs {
            (prefs)
        }
        div class="results" {
            @for card in cards { (card) }
        }
        @if let Some(token) = nextpage {
            (load_more(id, token))
        }
    }
}

/// The body of the load-more fragment: the cards of one playlist page and,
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

/// The web-side check that `id` may be sent to the extractor: 2 to 64
/// characters, letters, digits, dashes and underscores. Stricter than the
/// JSON route, which only rejects empty IDs.
pub(crate) fn valid_playlist_id(id: &str) -> bool {
    (2..=64).contains(&id.len())
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

/// A friendly playlist error inside the layout shell, without internals.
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
        Html(layout("Playlist", session, "", body).into_string()),
    )
        .into_response()
}

/// The fragment view of a playlist error: an error box htmx can swap in.
fn fragment_error() -> Response {
    Html(
        html! {
            div class="error" { "Playlist is temporarily unavailable. Please try again in a minute." }
        }
        .into_string(),
    )
        .into_response()
}

/// The fragment view of a missing playlist: a 404 error box htmx can swap
/// in.
fn fragment_not_found() -> Response {
    (
        StatusCode::NOT_FOUND,
        Html(
            html! {
                div class="error" { "Playlist not found." }
            }
            .into_string(),
        ),
    )
        .into_response()
}

/// `GET /ui/playlist/<id>`: the full playlist page. An invalid ID is a
/// friendly 400, a missing playlist a friendly 404 and any other extractor
/// failure a friendly 502, none with internals.
pub async fn playlist_page<E>(
    state: State<ApiState<E>>,
    session: Result<WebSession, WebSessionRejection>,
    Path(id): Path<String>,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    let view = session.as_ref().ok().map(SessionView::from_session);
    if !valid_playlist_id(&id) {
        return error_page(
            StatusCode::BAD_REQUEST,
            "Invalid playlist ID",
            "Playlist IDs must be 2 to 64 characters long and may only contain \
             letters, digits, dashes and underscores.",
            view.as_ref(),
        );
    }
    // A local playlist (a hyphenated UUID) comes from the account database.
    if state.db.is_some()
        && let Some(local) = crate::user_playlists::local_playlist_id(&id)
    {
        return crate::user_playlists::local_playlist_page(
            &state,
            session.as_ref().ok(),
            local,
            None,
        )
        .await;
    }
    // The remember-positions form under the header: only for a signed-in
    // user with an account database, hidden when the lookup fails.
    let prefs: Option<Markup> = match (session.as_ref().ok(), state.db.as_ref()) {
        (Some(session), Some(db)) => match db.session_user(&session.token_hash).await {
            Ok(Some((user, _))) => match playlist_remember(db, &user, &id).await {
                Ok(remember) => Some(crate::playlist_prefs::prefs_form(
                    &session.csrf,
                    &id,
                    remember,
                )),
                Err(_) => None,
            },
            _ => None,
        },
        _ => None,
    };
    match state.0.extractor.playlist(&id).await {
        Ok(playlist) => {
            let cards = playlist_cards(&playlist.related_streams, &id);
            let title = playlist.name.clone().unwrap_or_else(|| id.to_string());
            Html(
                layout(
                    &title,
                    view.as_ref(),
                    "",
                    playlist_body(
                        &playlist,
                        &id,
                        &cards,
                        playlist.nextpage.as_deref(),
                        prefs.as_ref(),
                    ),
                )
                .into_string(),
            )
            .into_response()
        }
        Err(ExtractError::NotFound) => error_page(
            StatusCode::NOT_FOUND,
            "Playlist not found",
            "The playlist does not exist or is unavailable.",
            view.as_ref(),
        ),
        Err(_) => error_page(
            StatusCode::BAD_GATEWAY,
            "Playlist is temporarily unavailable",
            "The extractor could not answer. Please try again in a minute.",
            view.as_ref(),
        ),
    }
}

/// `GET /ui/playlist/<id>/more?page=<token>`: the load-more fragment of one
/// playlist page. The `page` parameter carries the extractor's opaque
/// next-page token; a missing playlist is a 404 error box and any other
/// error a 200 error box, both swappable fragments instead of a full page.
pub async fn playlist_more<E>(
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
    if !valid_playlist_id(&id) || page.is_empty() {
        return fragment_error();
    }
    match state.0.extractor.playlist_next(&id, &page).await {
        Ok(result) => {
            let cards = playlist_cards(&result.related_streams, &id);
            Html(fragment_body(&id, &cards, result.nextpage.as_deref()).into_string())
                .into_response()
        }
        Err(ExtractError::NotFound) => fragment_not_found(),
        Err(_) => fragment_error(),
    }
}
