//! `POST /x/app/v1/progress` (api-app-3, A6): watch progress an app
//! recorded while it was offline, in one request. Each entry says when it
//! was watched, so an old report never replaces a newer position from
//! another device. While online, `POST /x/history` stays the way.

use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use extractor::Extractor;
use model::VideoId;
use serde::Deserialize;
use time::OffsetDateTime;

use crate::accounts::{NOT_ENABLED, authenticate};
use crate::api_error::ApiError;
use crate::config::ApiState;
use crate::playlists::snapshot_videos;

/// The most entries of one request.
const MAX_ENTRIES: usize = 50;

#[derive(Deserialize)]
struct Report {
    entries: Vec<Entry>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    video_id: String,
    /// Seconds.
    position: i64,
    duration: Option<i64>,
    /// Unix milliseconds.
    watched_at: i64,
}

/// One checked entry.
#[derive(Debug, PartialEq)]
struct Watched {
    id: VideoId,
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
        let id = VideoId::try_new(&entry.video_id).map_err(|_| refuse("invalid video ID"))?;
        if entry.position < 0 || entry.duration.is_some_and(|duration| duration < 0) {
            return Err(refuse("position and duration are not negative"));
        }
        let nanos = i128::from(entry.watched_at) * 1_000_000;
        let at = OffsetDateTime::from_unix_timestamp_nanos(nanos)
            .map_err(|_| refuse("watchedAt is out of range"))?;
        Ok(Watched {
            id,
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
        id,
        position,
        duration,
        at,
    } in entries
    {
        let lacks_title = database
            .record_past_watch(user.id, id.as_str(), position, duration, at)
            .await
            .map_err(failed)?;
        if lacks_title && !untitled.contains(&id) {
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

#[cfg(test)]
#[path = "app_progress_tests.rs"]
mod app_progress_tests;
