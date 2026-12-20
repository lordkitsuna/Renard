//! The signed-in user's watch history page (ux-1). `GET /ui/history` lists
//! the latest watches as cards, newest first, each with a remove button,
//! "Older" paging by watch time, a pause/resume switch, and a clear-all
//! form behind a confirmation box. The rows are the ones the web player
//! and `POST /x/history` already write.

use std::collections::HashMap;

use axum::body::Bytes;
use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::response::Response;
use extractor::Extractor;
use maud::{Markup, html};
use time::OffsetDateTime;

use api::{ApiState, HistoryRow, PeerAddr, WebSession, WebSessionRejection, parse_form};

use crate::api_keys::{FormPolicy, form_checks_with, render};
use crate::card::{CardItem, ItemKind, item_card};

/// The page, and where every form returns to.
const PAGE: &str = "/ui/history";
/// Watches per page.
pub(crate) const PAGE_SIZE: usize = 30;
/// The largest button-form post (CSRF plus one short field).
const MAX_FORM_BODY: usize = 4096;

/// How long ago `then` was, in words: `just now`, `5 minutes ago`,
/// `3 hours ago`, `2 days ago`, or the date for anything older than a week.
pub(crate) fn watched_ago(then: OffsetDateTime, now: OffsetDateTime) -> String {
    let secs = (now - then).whole_seconds().max(0);
    let plural = |n: i64, unit: &str| {
        if n == 1 {
            format!("1 {unit} ago")
        } else {
            format!("{n} {unit}s ago")
        }
    };
    match secs {
        0..60 => "just now".to_string(),
        60..3_600 => plural(secs / 60, "minute"),
        3_600..86_400 => plural(secs / 3_600, "hour"),
        86_400..604_800 => plural(secs / 86_400, "day"),
        _ => crate::format::format_upload_date(&then.date().to_string()),
    }
}

/// The channel page of a stored uploader URL (`/channel/<id>` from the
/// extractor, or an already-local `/ui/...` path).
fn channel_href(url: &str) -> Option<String> {
    if url.starts_with("/ui/") {
        Some(url.to_owned())
    } else {
        url.strip_prefix("/channel/")
            .filter(|id| !id.is_empty() && !id.contains(['/', '?', '#']))
            .map(|id| format!("/ui/channel/{id}"))
    }
}

/// The card of one watch: the stored title and thumbnail (YouTube's own
/// thumbnail when none was stored), and when it was watched and where it
/// stopped.
fn watch_card(row: &HistoryRow, now: OffsetDateTime) -> CardItem {
    let duration = row
        .duration
        .and_then(|d| u64::try_from(d).ok())
        .filter(|d| *d > 0);
    let position = u64::try_from(row.position_seconds).unwrap_or(0);
    let progress = match duration {
        Some(total) if position + 10 >= total => " · finished".to_string(),
        Some(total) => format!(
            " · stopped at {} of {}",
            crate::format::format_duration(position),
            crate::format::format_duration(total)
        ),
        None if position > 0 => {
            format!(" · stopped at {}", crate::format::format_duration(position))
        }
        None => String::new(),
    };
    CardItem {
        kind: ItemKind::Video,
        title: row
            .title
            .clone()
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| row.video_id.clone()),
        url: format!("/ui/watch?v={}", row.video_id),
        thumbnail: Some(
            row.thumbnail_url
                .clone()
                .filter(|t| !t.is_empty())
                .unwrap_or_else(|| {
                    format!("https://i.ytimg.com/vi/{}/hqdefault.jpg", row.video_id)
                }),
        ),
        channel_name: row.uploader_name.clone().filter(|n| !n.is_empty()),
        channel_url: row.uploader_url.as_deref().and_then(channel_href),
        duration_secs: duration,
        views: None,
        published_text: Some(format!(
            "Watched {}{progress}",
            watched_ago(row.watched_at, now)
        )),
        live_viewers: None,
    }
}

/// Whether new watches are saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Recording {
    /// Watches are saved (the default).
    On,
    /// The user paused history.
    Paused,
}

/// Which page of the history is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HistoryPage {
    /// The newest watches.
    First,
    /// A page reached with "Older".
    Older,
}

/// The body of `/ui/history`; `rows` are YouTube watches, newest first.
pub(crate) fn history_body(
    rows: &[HistoryRow],
    recording: Recording,
    csrf: &str,
    page: HistoryPage,
    now: OffsetDateTime,
) -> Markup {
    let enabled = recording == Recording::On;
    let older = page == HistoryPage::Older;
    html! {
        h1 { "History" }
        div class="history-controls" {
            p class="muted" {
                @if enabled {
                    "Videos you watch while signed in are kept here, with where you stopped."
                } @else {
                    "History is paused: new watches are not saved."
                }
            }
            form class="inline-form" method="post" action="/ui/history/pause" hx-boost="false" {
                input type="hidden" name="csrf" value=(csrf) ;
                input type="hidden" name="enabled" value=(if enabled { "false" } else { "true" }) ;
                button type="submit" class="quiet" {
                    @if enabled { "Pause history" } @else { "Resume history" }
                }
            }
            @if !rows.is_empty() && !older {
                form class="inline-form" method="post" action="/ui/history/clear" hx-boost="false" {
                    input type="hidden" name="csrf" value=(csrf) ;
                    label {
                        input type="checkbox" name="confirm" value="yes" required ;
                        " Yes, clear everything"
                    }
                    button type="submit" class="danger" { "Clear history" }
                }
            }
        }
        @if rows.is_empty() {
            p class="history-empty" {
                @if older { "No older watches." } @else { "Nothing here yet: videos you watch will show up here." }
            }
        } @else {
            div class="results" {
                @for row in rows {
                    div class="history-item" {
                        (item_card(&watch_card(row, now)))
                        form class="history-remove" method="post" action="/ui/history/remove"
                            hx-boost="false" {
                            input type="hidden" name="csrf" value=(csrf) ;
                            input type="hidden" name="video_id" value=(row.video_id) ;
                            button type="submit" class="quiet" { "Remove" }
                        }
                    }
                }
            }
        }
        @if rows.len() >= PAGE_SIZE {
            @if let Some(last) = rows.last() {
                p class="history-more" {
                    a class="button-link" href=(format!("{PAGE}?before={}", last.watched_at.unix_timestamp_nanos())) {
                        "Older"
                    }
                }
            }
        }
    }
}

/// `GET /ui/history[?before=<unix ns>]`: one page of the user's watches.
pub async fn history_page<E>(
    state: State<ApiState<E>>,
    session: Result<WebSession, WebSessionRejection>,
    Query(query): Query<HashMap<String, String>>,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    let login = format!("/ui/login?next={PAGE}");
    let session = match session {
        Ok(session) => session,
        Err(WebSessionRejection::NotEnabled) => return crate::pages::not_enabled_page(),
        Err(WebSessionRejection::Unauthorized) => return crate::pages::redirect(&login),
    };
    let Some(db) = state.db.as_ref() else {
        return crate::pages::not_enabled_page();
    };
    let Ok(Some((user, _))) = db.session_user(&session.token_hash).await else {
        return crate::pages::redirect(&login);
    };
    let before = query
        .get("before")
        .and_then(|v| v.parse::<i128>().ok())
        .and_then(|ns| OffsetDateTime::from_unix_timestamp_nanos(ns).ok());
    let limit = i64::try_from(PAGE_SIZE).unwrap_or(30);
    let body = match db.list_history(user.id, limit, before).await {
        Ok(rows) => {
            let rows: Vec<HistoryRow> = rows
                .into_iter()
                .filter(|r| r.service == "youtube")
                .collect();
            let recording = if user.history_enabled {
                Recording::On
            } else {
                Recording::Paused
            };
            let page = if before.is_some() {
                HistoryPage::Older
            } else {
                HistoryPage::First
            };
            history_body(
                &rows,
                recording,
                &session.csrf,
                page,
                OffsetDateTime::now_utc(),
            )
        }
        Err(_) => html! {
            h1 { "History" }
            p class="error" { "History could not be loaded. Please try again in a minute." }
        },
    };
    render(&session, "History", body)
}

/// The page shown when a history change could not be stored.
fn not_saved(session: &WebSession) -> Response {
    render(
        session,
        "History",
        html! {
            h1 { "History" }
            p class="error" { "That change could not be saved. Please try again in a minute." }
            p { a href=(PAGE) { "Back to your history" } }
        },
    )
}

/// The checks every history form shares; the verified session and user.
async fn checked<E>(
    state: &ApiState<E>,
    session: Result<WebSession, WebSessionRejection>,
    peer: PeerAddr,
    headers: &HeaderMap,
    body: &Bytes,
    fields: &HashMap<String, String>,
) -> Result<(WebSession, uuid::Uuid), Box<Response>>
where
    E: Extractor + Send + Sync + 'static,
{
    let policy = FormPolicy {
        max_body: MAX_FORM_BODY,
        next: PAGE,
    };
    form_checks_with(state, session, peer, headers, body, fields, policy).await
}

/// `POST /ui/history/remove`: forget one watch, then show the page again.
pub async fn remove_post<E>(
    state: State<ApiState<E>>,
    session: Result<WebSession, WebSessionRejection>,
    peer: PeerAddr,
    headers: HeaderMap,
    body: Bytes,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    let fields = parse_form(&String::from_utf8_lossy(&body));
    let (session, user) = match checked(&state, session, peer, &headers, &body, &fields).await {
        Ok(verified) => verified,
        Err(response) => return *response,
    };
    let Some(db) = state.db.as_ref() else {
        return crate::pages::not_enabled_page();
    };
    let video = fields
        .get("video_id")
        .map(String::as_str)
        .unwrap_or_default();
    // A row that is already gone (`Ok(false)`) needs no message.
    match db.delete_watch(user, video).await {
        Ok(_) => crate::pages::redirect(PAGE),
        Err(_) => not_saved(&session),
    }
}

/// `POST /ui/history/clear`: forget every watch, only with the confirmation
/// box ticked.
pub async fn clear_post<E>(
    state: State<ApiState<E>>,
    session: Result<WebSession, WebSessionRejection>,
    peer: PeerAddr,
    headers: HeaderMap,
    body: Bytes,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    let fields = parse_form(&String::from_utf8_lossy(&body));
    let (session, user) = match checked(&state, session, peer, &headers, &body, &fields).await {
        Ok(verified) => verified,
        Err(response) => return *response,
    };
    let Some(db) = state.db.as_ref() else {
        return crate::pages::not_enabled_page();
    };
    if fields.get("confirm").is_none_or(|v| v != "yes") {
        return crate::pages::redirect(PAGE);
    }
    match db.clear_history(user).await {
        Ok(()) => crate::pages::redirect(PAGE),
        Err(_) => not_saved(&session),
    }
}

/// `POST /ui/history/pause`: turn saving new watches off (`enabled=false`)
/// or back on (`enabled=true`).
pub async fn pause_post<E>(
    state: State<ApiState<E>>,
    session: Result<WebSession, WebSessionRejection>,
    peer: PeerAddr,
    headers: HeaderMap,
    body: Bytes,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    let fields = parse_form(&String::from_utf8_lossy(&body));
    let (session, user) = match checked(&state, session, peer, &headers, &body, &fields).await {
        Ok(verified) => verified,
        Err(response) => return *response,
    };
    let Some(db) = state.db.as_ref() else {
        return crate::pages::not_enabled_page();
    };
    let enabled = fields.get("enabled").is_some_and(|v| v == "true");
    match db.set_history_enabled(user, enabled).await {
        Ok(()) => crate::pages::redirect(PAGE),
        Err(_) => not_saved(&session),
    }
}
