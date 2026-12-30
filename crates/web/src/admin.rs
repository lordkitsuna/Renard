//! `/ui/admin` (admin-metrics-1): the instance overview for admins — the
//! same figures as `/x/admin/overview`. Signed-out visitors go to the
//! sign-in page; signed-in non-admins get the plain not-found page.

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse, Response};
use extractor::Extractor;
use maud::{Markup, html};

use api::{AdminOverview, ApiState, WebSession, WebSessionRejection};

use crate::api_keys::{render, session_user_id};
use crate::layout::{SessionView, layout};

/// Bytes as a short human size ("12.3 MB").
pub(crate) fn human_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// Seconds as "3d 4h 5m" (minutes only below an hour).
pub(crate) fn human_uptime(seconds: u64) -> String {
    let days = seconds / 86_400;
    let hours = (seconds % 86_400) / 3600;
    let minutes = (seconds % 3600) / 60;
    match (days, hours) {
        (0, 0) => format!("{minutes}m"),
        (0, _) => format!("{hours}h {minutes}m"),
        _ => format!("{days}d {hours}h {minutes}m"),
    }
}

/// The overview page body.
pub(crate) fn admin_body(overview: &AdminOverview) -> Markup {
    let row = |label: &str, value: String| {
        html! { tr { th scope="row" { (label) } td { (value) } } }
    };
    html! {
        h1 { "Instance overview" }
        table class="admin-table" {
            tbody {
                (row("Version", overview.version.to_owned()))
                (row("Uptime", overview.uptime_secs.map_or("unknown".to_owned(), human_uptime)))
                (row("Memory (RSS)", overview.rss_bytes.map_or("unknown".to_owned(), human_bytes)))
                (row("Twitch chat relays", overview.twitch_chat_channels.to_string()))
                (row("YouTube chat pollers", overview.youtube_chat_videos.to_string()))
                (row("SABR sessions", overview.sabr_sessions.to_string()))
                (row("Twitch sign-ins in progress", overview.pending_twitch_links.to_string()))
            }
        }
        h2 { "Stored" }
        @match &overview.counts {
            Some(counts) => {
                table class="admin-table" {
                    tbody {
                        (row("Accounts", counts.users.to_string()))
                        (row("Active sessions", counts.sessions.to_string()))
                        (row("YouTube subscriptions", counts.youtube_subscriptions.to_string()))
                        (row("Twitch follows", counts.twitch_follows.to_string()))
                        (row("Tracked channels", counts.tracked_channels.to_string()))
                        (row("Feed items", counts.feed_items.to_string()))
                        (row("Playlists", counts.playlists.to_string()))
                        (row("Playlist videos", counts.playlist_videos.to_string()))
                        (row("Watch history entries", counts.watch_history.to_string()))
                        (row("API keys", counts.api_keys.to_string()))
                        (row("Database size", human_bytes(u64::try_from(counts.database_bytes).unwrap_or(0))))
                    }
                }
            }
            None => p class="form-error" { "The database figures are unavailable right now." }
        }
        p class="admin-hint" {
            "The same figures as JSON: " code { "GET /x/admin/overview" } " (admin credentials)."
        }
    }
}

/// `GET /ui/admin`.
pub async fn admin_page<E>(
    state: State<ApiState<E>>,
    session: Result<WebSession, WebSessionRejection>,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    let session = match session {
        Ok(session) => session,
        Err(WebSessionRejection::Unavailable) => return crate::pages::unavailable_page(),
        Err(WebSessionRejection::NotEnabled) => return crate::pages::not_enabled_page(),
        Err(WebSessionRejection::Unauthorized) => {
            return crate::pages::redirect("/ui/login?next=/ui/admin");
        }
    };
    let admin = match session_user_id(&state, &session).await {
        Some(user) => api::user_is_admin(&state, user).await,
        None => false,
    };
    if !admin {
        let view = SessionView::from_session(&session);
        return (
            StatusCode::NOT_FOUND,
            Html(layout("Not found", Some(&view), "", html! { h1 { "Not found" } }).into_string()),
        )
            .into_response();
    }
    let overview = api::admin_overview(&state).await;
    render(&session, "Instance overview", admin_body(&overview))
}

#[cfg(test)]
#[path = "admin_tests.rs"]
mod tests;
