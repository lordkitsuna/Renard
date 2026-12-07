//! The admin overview (admin-metrics-1): how the instance is doing, for
//! accounts with `is_admin`. `GET /x/admin/overview` answers JSON (bearer
//! token, API key or the web session cookie of an admin; 404 for anyone
//! else, so the route does not advertise itself), and the web UI shows the
//! same at `/ui/admin`.

use std::sync::OnceLock;
use std::time::Instant;

use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, header};
use axum::response::{IntoResponse, Response};
use extractor::Extractor;
use serde_json::json;
use uuid::Uuid;

use crate::api_error::ApiError;
use crate::config::ApiState;

static STARTED: OnceLock<Instant> = OnceLock::new();

/// Notes the process start (the first call wins); the overview's uptime
/// counts from here.
pub fn mark_started() {
    STARTED.get_or_init(Instant::now);
}

/// The instance at a glance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdminOverview {
    /// The server version.
    pub version: &'static str,
    /// Seconds since [`mark_started`]; `None` before it ran.
    pub uptime_secs: Option<u64>,
    /// The process's resident memory in bytes (Linux; `None` elsewhere).
    pub rss_bytes: Option<u64>,
    /// Stored rows; `None` without a database or when the query failed.
    pub counts: Option<db::InstanceCounts>,
    /// Twitch channels with an open chat relay.
    pub twitch_chat_channels: usize,
    /// YouTube live videos with an open chat poller.
    pub youtube_chat_videos: usize,
    /// SABR stream sessions handed out.
    pub sabr_sessions: usize,
    /// Twitch sign-ins in progress.
    pub pending_twitch_links: usize,
}

/// The resident set size from `/proc/self/status` (`VmRSS: N kB`).
fn rss_bytes() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|line| line.starts_with("VmRSS:"))?;
    let kb: u64 = line
        .trim_start_matches("VmRSS:")
        .trim()
        .trim_end_matches("kB")
        .trim()
        .parse()
        .ok()?;
    Some(kb * 1024)
}

/// The overview of this instance now.
pub async fn admin_overview<E>(state: &ApiState<E>) -> AdminOverview {
    let counts = match &state.db {
        Some(db) => db.instance_counts().await.ok(),
        None => None,
    };
    AdminOverview {
        version: env!("CARGO_PKG_VERSION"),
        uptime_secs: STARTED.get().map(|started| started.elapsed().as_secs()),
        rss_bytes: rss_bytes(),
        counts,
        twitch_chat_channels: state.chat_hub.channel_count(),
        youtube_chat_videos: state.youtube_chat_hub.channel_count(),
        sabr_sessions: state.sabr.session_count(),
        pending_twitch_links: state.twitch_links.len(),
    }
}

/// Whether `user` is an admin of this instance.
///
/// # Errors
/// None reported: an unknown user or a failed lookup is "not an admin".
pub async fn user_is_admin<E>(state: &ApiState<E>, user: Uuid) -> bool {
    let Some(db) = &state.db else {
        return false;
    };
    matches!(db.user_by_id(user).await, Ok(Some(found)) if found.is_admin)
}

/// The overview as JSON (camelCase; `counts` null without a database).
#[must_use]
pub fn overview_json(overview: &AdminOverview) -> serde_json::Value {
    let counts = overview.counts.as_ref().map(|counts| {
        json!({
            "users": counts.users,
            "sessions": counts.sessions,
            "youtubeSubscriptions": counts.youtube_subscriptions,
            "twitchFollows": counts.twitch_follows,
            "trackedChannels": counts.tracked_channels,
            "feedItems": counts.feed_items,
            "playlists": counts.playlists,
            "playlistVideos": counts.playlist_videos,
            "watchHistory": counts.watch_history,
            "apiKeys": counts.api_keys,
            "databaseBytes": counts.database_bytes,
        })
    });
    json!({
        "version": overview.version,
        "uptimeSecs": overview.uptime_secs,
        "rssBytes": overview.rss_bytes,
        "counts": counts,
        "twitchChatChannels": overview.twitch_chat_channels,
        "youtubeChatVideos": overview.youtube_chat_videos,
        "sabrSessions": overview.sabr_sessions,
        "pendingTwitchLinks": overview.pending_twitch_links,
    })
}

/// `GET /x/admin/overview`: the overview for an admin (bearer token, API
/// key, or web session cookie); 404 for everyone else.
pub(crate) async fn admin_overview_route<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
) -> Result<Response, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let user = match crate::accounts::authenticate(&state, &headers).await {
        Ok((user, _)) => Some(user.id),
        Err(_) => crate::sabr_proxy::viewer_id(&state, &headers).await,
    };
    let admin = match user {
        Some(user) => user_is_admin(&state, user).await,
        None => false,
    };
    if !admin {
        return Err(ApiError::not_found("not found"));
    }
    let overview = admin_overview(&state).await;
    let mut response = Json(overview_json(&overview)).into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(response)
}

#[cfg(test)]
#[path = "admin_tests.rs"]
mod tests;
