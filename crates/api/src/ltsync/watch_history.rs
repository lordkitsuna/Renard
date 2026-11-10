//! The /v1/watch_history routes: upsert, metadata patch, single get, the
//! paged list and the two deletes. They share the watch-history rows of the
//! Piped /x/history routes.

use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::http::StatusCode;
use axum::response::Json;
use serde::Deserialize;
use serde::Serialize;

use crate::config::ApiState;
use crate::ltsync::error::{LtError, authenticated};
use crate::ltsync::playlists::{LtCreateVideo, check_video_limits};
use crate::ltsync::subscriptions::LtChannel;
use crate::playlists::valid_video_ids;

const INVALID_REQUEST: &str = "Invalid request sent.";
const VIDEO_NOT_FOUND: &str = "Video not found.";
const WATCHED_STATES: [&str; 4] = ["planned", "watching", "completed", "dropped"];
const DEFAULT_PAGE_SIZE: i64 = 20;
const MAX_PAGE_SIZE: i64 = 100;
const MAX_ADDED_DATE_MS: i64 = 253_402_300_799_000;

/// The v1 metadata of one watch-history entry.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub(crate) struct LtWatchHistoryItem {
    added_date: i64,
    watched_state: String,
    position_millis: Option<i64>,
}

/// The v1 watch-history entry: the metadata and the video it belongs to.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub(crate) struct LtWatchEntry {
    metadata: Option<LtWatchHistoryItem>,
    video: Option<LtCreateVideo>,
}

/// The query parameters of the list route.
#[derive(Deserialize)]
pub(crate) struct ListWatchParams {
    page: Option<i64>,
    page_size: Option<i64>,
    state: Option<String>,
}

/// The (offset, limit) of one list page; a missing or non-positive page
/// counts as one, a missing or non-positive page size as the default and a
/// page size above the maximum is clamped.
pub(crate) fn page_window(page: Option<i64>, page_size: Option<i64>) -> (i64, i64) {
    let page = page.unwrap_or(1).max(1);
    let limit = match page_size {
        Some(size) if size > 0 => size.min(MAX_PAGE_SIZE),
        _ => DEFAULT_PAGE_SIZE,
    };
    ((page - 1).saturating_mul(limit), limit)
}

/// Whether `added_date` is a non-negative epoch-millis value inside the
/// range the database stores (9999-12-31T23:59:59Z at most).
pub(crate) fn valid_added_date(added_date: i64) -> bool {
    (0..=MAX_ADDED_DATE_MS).contains(&added_date)
}

/// Whether `state` is one of the four v1 watched states.
pub(crate) fn valid_watched_state(state: &str) -> bool {
    WATCHED_STATES.contains(&state)
}

/// The metadata and video of an entry whose fields are all valid; 400 when
/// anything is missing or malformed.
fn valid_entry(body: &LtWatchEntry) -> Result<(LtWatchHistoryItem, LtCreateVideo), LtError> {
    let Some(metadata) = &body.metadata else {
        return Err(LtError::bad_request(INVALID_REQUEST));
    };
    let Some(video) = &body.video else {
        return Err(LtError::bad_request(INVALID_REQUEST));
    };
    if !valid_watched_state(&metadata.watched_state) {
        return Err(LtError::bad_request(INVALID_REQUEST));
    }
    if !valid_added_date(metadata.added_date) {
        return Err(LtError::bad_request(INVALID_REQUEST));
    }
    if metadata
        .position_millis
        .is_some_and(|position| position < 0)
    {
        return Err(LtError::bad_request(INVALID_REQUEST));
    }
    valid_video_ids(std::slice::from_ref(&video.id))
        .map_err(|_| LtError::bad_request(INVALID_REQUEST))?;
    check_video_limits(video)?;
    Ok((metadata.clone(), video.clone()))
}

/// The stored form of an incoming v1 watch entry.
fn entry_to_watch(metadata: &LtWatchHistoryItem, video: &LtCreateVideo) -> db::WatchV1 {
    db::WatchV1 {
        video_id: video.id.clone(),
        title: Some(video.title.clone()),
        thumbnail_url: Some(video.thumbnail_url.clone()),
        duration: (video.duration >= 0).then_some(video.duration),
        upload_date: Some(video.upload_date),
        uploader_channel_id: Some(video.uploader.id.clone()),
        uploader_name: Some(video.uploader.name.clone()),
        uploader_avatar: video.uploader.avatar.clone(),
        uploader_verified: video.uploader.verified,
        watched_state: metadata.watched_state.clone(),
        position_millis: metadata.position_millis,
        added_date: metadata.added_date,
    }
}

/// The v1 form of a stored watch; the missing fields fall back to their
/// defaults.
fn watch_to_entry(watch: &db::WatchV1) -> LtWatchEntry {
    LtWatchEntry {
        metadata: Some(LtWatchHistoryItem {
            added_date: watch.added_date,
            watched_state: watch.watched_state.clone(),
            position_millis: watch.position_millis,
        }),
        video: Some(LtCreateVideo {
            id: watch.video_id.clone(),
            title: watch.title.clone().unwrap_or_default(),
            thumbnail_url: watch.thumbnail_url.clone().unwrap_or_default(),
            duration: watch.duration.unwrap_or(-1),
            upload_date: watch.upload_date.unwrap_or(0),
            uploader: LtChannel {
                id: watch.uploader_channel_id.clone().unwrap_or_default(),
                name: watch.uploader_name.clone().unwrap_or_default(),
                avatar: watch.uploader_avatar.clone(),
                verified: watch.uploader_verified,
            },
        }),
    }
}

/// Upserts one entry and echoes it; a stored history switch leaves the rows
/// untouched but still answers 200 with the body.
pub(crate) async fn ltsync_put_watch_history<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<LtWatchEntry>, LtError> {
    let (db, user) = authenticated(&state, &headers).await?;
    let parsed: LtWatchEntry =
        serde_json::from_slice(&body).map_err(|_| LtError::bad_request(INVALID_REQUEST))?;
    let (metadata, video) = valid_entry(&parsed)?;
    if user.history_enabled {
        db.upsert_watch_v1(user.id, &entry_to_watch(&metadata, &video))
            .await
            .map_err(|_| LtError::unavailable("history storage failed"))?;
    }
    Ok(Json(LtWatchEntry {
        metadata: Some(metadata),
        video: Some(video),
    }))
}

/// Updates the metadata of one entry; 404 when there is no such entry.
pub(crate) async fn ltsync_patch_watch_history<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    Path(video_id): Path<String>,
    body: Bytes,
) -> Result<StatusCode, LtError> {
    let (db, user) = authenticated(&state, &headers).await?;
    valid_video_ids(std::slice::from_ref(&video_id))
        .map_err(|_| LtError::bad_request(INVALID_REQUEST))?;
    let parsed: LtWatchHistoryItem =
        serde_json::from_slice(&body).map_err(|_| LtError::bad_request(INVALID_REQUEST))?;
    if !valid_watched_state(&parsed.watched_state) {
        return Err(LtError::bad_request(INVALID_REQUEST));
    }
    if !valid_added_date(parsed.added_date)
        || parsed.position_millis.is_some_and(|position| position < 0)
    {
        return Err(LtError::bad_request(INVALID_REQUEST));
    }
    let updated = db
        .update_watch_meta_v1(
            user.id,
            &video_id,
            &parsed.watched_state,
            parsed.position_millis,
            parsed.added_date,
        )
        .await
        .map_err(|_| LtError::unavailable("history storage failed"))?;
    if !updated {
        return Err(LtError::not_found(VIDEO_NOT_FOUND));
    }
    Ok(StatusCode::OK)
}

/// One entry by its video id; 404 when the user has no such entry.
pub(crate) async fn ltsync_get_watch_history<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    Path(video_id): Path<String>,
) -> Result<Json<LtWatchEntry>, LtError> {
    let (db, user) = authenticated(&state, &headers).await?;
    let Some(watch) = db
        .get_watch_v1(user.id, &video_id)
        .await
        .map_err(|_| LtError::unavailable("history lookup failed"))?
    else {
        return Err(LtError::not_found(VIDEO_NOT_FOUND));
    };
    Ok(Json(watch_to_entry(&watch)))
}

/// The user's entries, newest first, one page at a time.
pub(crate) async fn ltsync_list_watch_history<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    Query(params): Query<ListWatchParams>,
) -> Result<Json<Vec<LtWatchEntry>>, LtError> {
    let (db, user) = authenticated(&state, &headers).await?;
    let state = match &params.state {
        Some(state) if valid_watched_state(state) => Some(state.as_str()),
        Some(_) => return Err(LtError::bad_request(INVALID_REQUEST)),
        None => None,
    };
    let (offset, limit) = page_window(params.page, params.page_size);
    let rows = db
        .list_watch_v1(user.id, offset, limit, state)
        .await
        .map_err(|_| LtError::unavailable("history lookup failed"))?;
    Ok(Json(rows.iter().map(watch_to_entry).collect()))
}

/// Removes one entry by its video id; an absent id still answers 200.
pub(crate) async fn ltsync_delete_watch_history<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    Path(video_id): Path<String>,
) -> Result<StatusCode, LtError> {
    let (db, user) = authenticated(&state, &headers).await?;
    db.delete_watch(user.id, &video_id)
        .await
        .map_err(|_| LtError::unavailable("history storage failed"))?;
    Ok(StatusCode::OK)
}

/// Removes every entry of the user.
pub(crate) async fn ltsync_clear_watch_history<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
) -> Result<StatusCode, LtError> {
    let (db, user) = authenticated(&state, &headers).await?;
    db.clear_history(user.id)
        .await
        .map_err(|_| LtError::unavailable("history storage failed"))?;
    Ok(StatusCode::OK)
}

#[cfg(test)]
#[path = "watch_history_tests.rs"]
mod tests;
