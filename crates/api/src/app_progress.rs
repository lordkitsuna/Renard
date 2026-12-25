//! `POST /x/app/v1/progress` (api-app-3, A6): watch progress an app
//! recorded while it was offline, in one request. Each entry says when it
//! was watched, so an old report never replaces a newer position from
//! another device. While online, `POST /x/history` stays the way.
//! Past Twitch broadcasts (api-app-5, G2) are reported the same way, and
//! `GET /x/app/v1/progress/twitch/{vodId}` tells where to resume; the watch
//! history itself lists YouTube videos only.

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Json;
use extractor::Extractor;
use model::VideoId;
use model::source::Service;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::accounts::{NOT_ENABLED, authenticate};
use crate::api_error::ApiError;
use crate::config::ApiState;
use crate::playlists::snapshot_videos;
use crate::twitch_vod::valid_vod_id;

/// The most entries of one request.
const MAX_ENTRIES: usize = 50;

/// The stored name of the service of past broadcasts.
const TWITCH: &str = "twitch";

#[derive(Deserialize)]
struct Report {
    entries: Vec<Entry>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    /// The service of `video_id`; YouTube when left out.
    #[serde(default)]
    service: Service,
    video_id: String,
    /// Seconds.
    position: i64,
    duration: Option<i64>,
    /// Unix milliseconds.
    watched_at: i64,
}

/// What was watched.
#[derive(Debug, PartialEq)]
enum Target {
    Video(VideoId),
    /// A past Twitch broadcast.
    Vod(String),
}

impl Target {
    fn new(service: Service, id: String) -> Option<Self> {
        match service {
            Service::YouTube => VideoId::try_new(&id).ok().map(Self::Video),
            Service::Twitch => valid_vod_id(&id).then_some(Self::Vod(id)),
        }
    }

    /// The service and id it is stored under.
    fn stored_as(&self) -> (&'static str, &str) {
        match self {
            Self::Video(id) => ("youtube", id.as_str()),
            Self::Vod(id) => (TWITCH, id),
        }
    }
}

/// One checked entry.
#[derive(Debug, PartialEq)]
struct Watched {
    target: Target,
    position: i64,
    duration: Option<i64>,
    at: OffsetDateTime,
}

/// The entries of the body; a time in the future (a phone with a wrong
/// clock) counts as now, or it would block every later position.
fn parse(body: &[u8], now: OffsetDateTime) -> Result<Vec<Watched>, ApiError> {
    let refuse = |why: &str| ApiError::invalid_request(why);
    let report: Report =
        serde_json::from_slice(body).map_err(|_| refuse("the body is not a progress report"))?;
    if report.entries.len() > MAX_ENTRIES {
        return Err(refuse("at most 50 entries"));
    }
    let check = |entry: Entry| {
        let target =
            Target::new(entry.service, entry.video_id).ok_or_else(|| refuse("invalid video ID"))?;
        if entry.position < 0 || entry.duration.is_some_and(|duration| duration < 0) {
            return Err(refuse("position and duration are not negative"));
        }
        let nanos = i128::from(entry.watched_at) * 1_000_000;
        let at = OffsetDateTime::from_unix_timestamp_nanos(nanos)
            .map_err(|_| refuse("watchedAt is out of range"))?;
        Ok(Watched {
            target,
            position: entry.position,
            duration: entry.duration,
            at: at.min(now),
        })
    };
    report.entries.into_iter().map(check).collect()
}

/// `POST /x/app/v1/progress`: 204, also when the user's history is off
/// (nothing is stored then).
pub(crate) async fn app_progress<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<StatusCode, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let (user, _source) = authenticate(&state, &headers).await?;
    let database = state
        .db
        .as_ref()
        .ok_or_else(|| ApiError::not_found(NOT_ENABLED))?;
    let entries = parse(&body, OffsetDateTime::now_utc())?;
    if !user.history_enabled {
        return Ok(StatusCode::NO_CONTENT);
    }
    let failed = |_| ApiError::service_unavailable("history storage failed");
    // Every position is stored before the slow lookups of missing titles.
    let mut untitled = Vec::new();
    for Watched {
        target,
        position,
        duration,
        at,
    } in entries
    {
        let (service, id) = target.stored_as();
        let lacks_title = database
            .record_past_watch(user.id, service, id, position, duration, at)
            .await
            .map_err(failed)?;
        // Broadcasts are not listed anywhere, so they need no title.
        if let Target::Video(id) = target
            && lacks_title
            && !untitled.contains(&id)
        {
            untitled.push(id);
        }
    }
    for details in snapshot_videos(&state.extractor, &untitled).await {
        database
            .describe_watch(user.id, &details)
            .await
            .map_err(failed)?;
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Where the user stopped; null if they never watched it.
#[derive(Serialize)]
pub(crate) struct Position {
    /// Seconds.
    position: Option<i64>,
}

/// `GET /x/app/v1/progress/twitch/{vodId}`
pub(crate) async fn vod_progress<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    Path(vod_id): Path<String>,
) -> Result<Json<Position>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let (user, _source) = authenticate(&state, &headers).await?;
    let database = state
        .db
        .as_ref()
        .ok_or_else(|| ApiError::not_found(NOT_ENABLED))?;
    if !valid_vod_id(&vod_id) {
        return Err(ApiError::invalid_request("invalid vod id"));
    }
    let position = database
        .watch_position(user.id, TWITCH, &vod_id)
        .await
        .map_err(|_| ApiError::service_unavailable("history lookup failed"))?;
    Ok(Json(Position { position }))
}

#[cfg(test)]
#[path = "app_progress_tests.rs"]
mod app_progress_tests;
