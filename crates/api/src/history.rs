//! Piped-compatible per-user watch history: recording, listing and the
//! per-user enabled switch.

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use db::HistoryRow;
use extractor::Extractor;
use model::streams::StreamItem;
use model::video_id::VideoId;
use time::OffsetDateTime;

use crate::accounts::{MessageResponse, NOT_ENABLED, authenticate};
use crate::api_error::ApiError;
use crate::config::ApiState;
use crate::playlists::snapshot_videos;
use crate::proxy_images::proxy_image;

const INVALID_REQUEST: &str = "Invalid request sent.";
const DEFAULT_HISTORY_LIMIT: i64 = 50;
const MAX_HISTORY_LIMIT: i64 = 200;
/// The largest instant the `time` crate can represent (9999-12-31T23:59:59Z);
/// a `before` past this saturates instead of failing.
const MAX_UNIX_NANOS: i128 = 253_402_300_799_999_999_999;

fn invalid_request() -> ApiError {
    ApiError::invalid_request(INVALID_REQUEST).user_facing()
}

/// The `limit` of the list query: default 50, capped at 200, at least 1.
fn parse_limit(raw: Option<i64>) -> Result<i64, ApiError> {
    let limit = raw.unwrap_or(DEFAULT_HISTORY_LIMIT);
    (1..=MAX_HISTORY_LIMIT)
        .contains(&limit)
        .then_some(limit)
        .ok_or_else(invalid_request)
}

/// The `before` epoch-millis of the list query; negative or overflowing
/// values are rejected, huge values saturate to the far future.
fn parse_before(raw: Option<i64>) -> Result<Option<OffsetDateTime>, ApiError> {
    let Some(millis) = raw else {
        return Ok(None);
    };
    if millis < 0 {
        return Err(invalid_request());
    }
    let nanos = i128::from(millis).saturating_mul(1_000_000);
    let nanos = nanos.min(MAX_UNIX_NANOS);
    let moment = OffsetDateTime::from_unix_timestamp_nanos(nanos).map_err(|_| invalid_request())?;
    Ok(Some(moment))
}

/// The fields of the record body after validation.
fn record_fields(body: &RecordWatchRequest) -> Result<(VideoId, i64, Option<i64>), ApiError> {
    let video_id = VideoId::try_new(&body.video_id).map_err(|_| invalid_request())?;
    if body.position < 0 {
        return Err(invalid_request());
    }
    let duration = match body.duration {
        Some(duration) if duration < 0 => return Err(invalid_request()),
        duration => duration,
    };
    Ok((video_id, body.position, duration))
}

/// The enabled switch of the settings body.
fn settings_enabled(body: &Bytes) -> Result<bool, ApiError> {
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct SettingsRequest {
        enabled: bool,
    }
    let parsed: SettingsRequest = serde_json::from_slice(body)
        .map_err(|_| ApiError::invalid_request(INVALID_REQUEST).user_facing())?;
    Ok(parsed.enabled)
}

/// The query parameters of the list route.
#[derive(serde::Deserialize)]
pub(crate) struct ListHistoryParams {
    #[serde(default)]
    limit: Option<i64>,
    #[serde(default)]
    before: Option<i64>,
    /// The previous page's last video id (`nextBeforeId`): rows of the
    /// same millisecond after it come next instead of being skipped.
    #[serde(default, rename = "beforeId")]
    before_id: Option<String>,
}

/// The body of the record route.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RecordWatchRequest {
    video_id: String,
    position: i64,
    #[serde(default)]
    duration: Option<i64>,
}

/// The unix timestamp of `moment` in milliseconds; out-of-range instants
/// saturate.
fn unix_millis(moment: OffsetDateTime) -> i64 {
    let millis = moment.unix_timestamp_nanos() / 1_000_000;
    i64::try_from(millis).unwrap_or(if millis > 0 { i64::MAX } else { i64::MIN })
}

/// One history item: the stream item with the stored position and watch time.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct HistoryItem {
    /// Always `youtube` (history covers YouTube videos), named like the
    /// media-server feed items (12-12).
    service: &'static str,
    /// The video id, as in the media-server feed items.
    id: String,
    #[serde(flatten)]
    stream: StreamItem,
    position: i64,
    watched_at: i64,
}

/// The response of the list route.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct HistoryResponse {
    items: Vec<HistoryItem>,
    next_before: Option<i64>,
    next_before_id: Option<String>,
}

/// The response of the settings routes.
#[derive(serde::Serialize)]
pub(crate) struct HistorySettingsResponse {
    enabled: bool,
}

fn stream_item(row: &HistoryRow, thumbnail: Option<String>) -> StreamItem {
    StreamItem {
        url: Some(format!("/watch?v={}", row.video_id)),
        r#type: Some("stream".to_string()),
        title: row.title.clone(),
        thumbnail,
        uploader_name: row.uploader_name.clone(),
        uploader_url: row.uploader_url.clone(),
        duration: row.duration.unwrap_or(-1),
        views: -1,
        uploaded: -1,
        ..Default::default()
    }
}

fn to_item(row: &HistoryRow, thumbnail: Option<String>) -> HistoryItem {
    HistoryItem {
        service: "youtube",
        id: row.video_id.clone(),
        stream: stream_item(row, thumbnail),
        position: row.position_seconds,
        watched_at: unix_millis(row.watched_at),
    }
}

/// List the user's watches, newest first.
pub(crate) async fn list_history<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    Query(params): Query<ListHistoryParams>,
) -> Result<Json<HistoryResponse>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let (user, _session) = authenticate(&state, &headers).await?;
    let db = state
        .db
        .as_ref()
        .ok_or_else(|| ApiError::not_found(NOT_ENABLED).user_facing())?;
    let limit = parse_limit(params.limit)?;
    let before = parse_before(params.before)?;
    let before_id = params
        .before_id
        .as_deref()
        .map(|id| VideoId::try_new(id).map_err(|_| invalid_request()))
        .transpose()?;
    let rows = db
        .list_history(
            user.id,
            limit,
            before.map(|at| (at, before_id.as_ref().map(VideoId::as_str))),
        )
        .await
        .map_err(|_| ApiError::unavailable("history lookup failed").user_facing())?;
    let items: Vec<HistoryItem> = rows
        .iter()
        .map(|row| {
            to_item(
                row,
                proxy_image(
                    row.thumbnail_url.clone(),
                    &state.public_url_proxy_base,
                    state.hash_secret.as_deref(),
                ),
            )
        })
        .collect();
    let last = items.last().filter(|_| items.len() as i64 == limit);
    let next_before = last.map(|item| item.watched_at);
    let next_before_id = last.map(|item| item.id.clone());
    Ok(Json(HistoryResponse {
        items,
        next_before,
        next_before_id,
    }))
}

/// Record a watch: one row per video, latest watch wins; a best-effort
/// metadata snapshot on the first record or when the title is still missing.
pub(crate) async fn record_watch<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<MessageResponse>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let (user, _session) = authenticate(&state, &headers).await?;
    let db = state
        .db
        .as_ref()
        .ok_or_else(|| ApiError::not_found(NOT_ENABLED).user_facing())?;
    if !user.history_enabled {
        return Ok(Json(MessageResponse {
            message: "ok".to_string(),
        }));
    }
    let parsed: RecordWatchRequest = serde_json::from_slice(&body)
        .map_err(|_| ApiError::invalid_request(INVALID_REQUEST).user_facing())?;
    let (video_id, position, duration) = record_fields(&parsed)?;
    let existing = db
        .get_watch(user.id, video_id.as_str())
        .await
        .map_err(|_| ApiError::unavailable("history lookup failed").user_facing())?;
    let need_snapshot = existing.as_ref().is_none_or(|row| row.title.is_none());
    let snapshot = if need_snapshot {
        snapshot_videos(&state.extractor, std::slice::from_ref(&video_id)).await
    } else {
        Vec::new()
    };
    let snapshot = snapshot.into_iter().next();
    let duration = duration.or_else(|| snapshot.as_ref().and_then(|s| s.duration));
    db.record_watch(
        user.id,
        video_id.as_str(),
        position,
        duration,
        snapshot.as_ref().and_then(|s| s.title.as_deref()),
        snapshot.as_ref().and_then(|s| s.uploader_name.as_deref()),
        snapshot.as_ref().and_then(|s| s.uploader_url.as_deref()),
        snapshot.as_ref().and_then(|s| s.thumbnail_url.as_deref()),
    )
    .await
    .map_err(|_| ApiError::unavailable("history storage failed").user_facing())?;
    Ok(Json(MessageResponse {
        message: "ok".to_string(),
    }))
}

/// One video's entry in the user's history (asked for by the media-server
/// integration: read when an item is opened, so a position set in another
/// client just before is picked up). 404 when the video is not in it.
pub(crate) async fn get_watch_entry<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    Path(video_id): Path<String>,
) -> Result<Json<HistoryItem>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let (user, _session) = authenticate(&state, &headers).await?;
    let db = state
        .db
        .as_ref()
        .ok_or_else(|| ApiError::not_found(NOT_ENABLED).user_facing())?;
    let video_id = VideoId::try_new(&video_id).map_err(|_| invalid_request())?;
    let row = db
        .get_watch(user.id, video_id.as_str())
        .await
        .map_err(|_| ApiError::unavailable("history lookup failed").user_facing())?
        .ok_or_else(|| ApiError::not_found("not in history").user_facing())?;
    let thumbnail = proxy_image(
        row.thumbnail_url.clone(),
        &state.public_url_proxy_base,
        state.hash_secret.as_deref(),
    );
    Ok(Json(to_item(&row, thumbnail)))
}

/// Remove one of the user's watches.
pub(crate) async fn delete_watch<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    Path(video_id): Path<String>,
) -> Result<Json<MessageResponse>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let (user, _session) = authenticate(&state, &headers).await?;
    let db = state
        .db
        .as_ref()
        .ok_or_else(|| ApiError::not_found(NOT_ENABLED).user_facing())?;
    let video_id = VideoId::try_new(&video_id).map_err(|_| invalid_request())?;
    db.delete_watch(user.id, video_id.as_str())
        .await
        .map_err(|_| ApiError::unavailable("history storage failed").user_facing())?;
    Ok(Json(MessageResponse {
        message: "ok".to_string(),
    }))
}

/// Remove all of the user's watches.
pub(crate) async fn clear_history<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
) -> Result<Json<MessageResponse>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let (user, _session) = authenticate(&state, &headers).await?;
    let db = state
        .db
        .as_ref()
        .ok_or_else(|| ApiError::not_found(NOT_ENABLED).user_facing())?;
    db.clear_history(user.id)
        .await
        .map_err(|_| ApiError::unavailable("history storage failed").user_facing())?;
    Ok(Json(MessageResponse {
        message: "ok".to_string(),
    }))
}

/// Read the user's history switch.
pub(crate) async fn get_history_settings<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
) -> Result<Json<HistorySettingsResponse>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let (user, _session) = authenticate(&state, &headers).await?;
    Ok(Json(HistorySettingsResponse {
        enabled: user.history_enabled,
    }))
}

/// Toggle the user's history switch.
pub(crate) async fn set_history_settings<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<HistorySettingsResponse>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let (user, _session) = authenticate(&state, &headers).await?;
    let db = state
        .db
        .as_ref()
        .ok_or_else(|| ApiError::not_found(NOT_ENABLED).user_facing())?;
    let enabled = settings_enabled(&body)?;
    db.set_history_enabled(user.id, enabled)
        .await
        .map_err(|_| ApiError::unavailable("history storage failed").user_facing())?;
    Ok(Json(HistorySettingsResponse { enabled }))
}

#[cfg(test)]
#[path = "history_tests.rs"]
mod tests;
