//! Per-user playlist prefs: the remember-positions flag per playlist.

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use extractor::Extractor;

use crate::accounts::{MessageResponse, NOT_ENABLED, authenticate};
use crate::api_error::ApiError;
use crate::config::ApiState;

const INVALID_REQUEST: &str = "Invalid request sent.";

/// One pref row as handed to clients.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PlaylistPrefItem {
    playlist_id: String,
    remember_positions: bool,
}

/// The body of the PUT: `{"rememberPositions": <bool>}`.
#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct SetPlaylistPrefRequest {
    remember_positions: bool,
}

fn invalid_request() -> ApiError {
    ApiError::invalid_request(INVALID_REQUEST).user_facing()
}

/// A playlist id in the path: 1 to 128 characters of `[A-Za-z0-9_-]`.
fn valid_playlist_id(id: &str) -> bool {
    (1..=128).contains(&id.len())
        && id
            .bytes()
            .all(|b| matches!(b, b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'_' | b'-'))
}

/// All of the user's prefs, in playlist-id order.
pub(crate) async fn list_playlist_prefs<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
) -> Result<Json<Vec<PlaylistPrefItem>>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let (user, _session) = authenticate(&state, &headers).await?;
    let db = state
        .db
        .as_ref()
        .ok_or_else(|| ApiError::not_found(NOT_ENABLED).user_facing())?;
    let rows = db
        .list_playlist_prefs(user.id)
        .await
        .map_err(|_| ApiError::unavailable("playlist pref lookup failed").user_facing())?;
    let items: Vec<PlaylistPrefItem> = rows
        .iter()
        .map(|row| PlaylistPrefItem {
            playlist_id: row.playlist_id.clone(),
            remember_positions: row.remember_positions,
        })
        .collect();
    Ok(Json(items))
}

/// Store or update the user's remember-positions flag for a playlist.
pub(crate) async fn set_playlist_pref<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    Path(playlist_id): Path<String>,
    body: Bytes,
) -> Result<Json<PlaylistPrefItem>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let (user, _session) = authenticate(&state, &headers).await?;
    let db = state
        .db
        .as_ref()
        .ok_or_else(|| ApiError::not_found(NOT_ENABLED).user_facing())?;
    if !valid_playlist_id(&playlist_id) {
        return Err(invalid_request());
    }
    let request: SetPlaylistPrefRequest = serde_json::from_slice(&body)
        .map_err(|_| ApiError::invalid_request(INVALID_REQUEST).user_facing())?;
    db.set_playlist_pref(user.id, &playlist_id, request.remember_positions)
        .await
        .map_err(|_| ApiError::unavailable("playlist pref storage failed").user_facing())?;
    Ok(Json(PlaylistPrefItem {
        playlist_id,
        remember_positions: request.remember_positions,
    }))
}

/// Remove the user's pref for a playlist; absent is still a success.
pub(crate) async fn delete_playlist_pref<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    Path(playlist_id): Path<String>,
) -> Result<Json<MessageResponse>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let (user, _session) = authenticate(&state, &headers).await?;
    let db = state
        .db
        .as_ref()
        .ok_or_else(|| ApiError::not_found(NOT_ENABLED).user_facing())?;
    if !valid_playlist_id(&playlist_id) {
        return Err(invalid_request());
    }
    db.delete_playlist_pref(user.id, &playlist_id)
        .await
        .map_err(|_| ApiError::unavailable("playlist pref storage failed").user_facing())?;
    Ok(Json(MessageResponse {
        message: "ok".to_string(),
    }))
}

#[cfg(test)]
#[path = "playlist_prefs_tests.rs"]
mod tests;
