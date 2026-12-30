//! Playlist import from a body of playlist names and video ids.

use axum::Json;
use axum::extract::State;
use axum::http::HeaderMap;
use extractor::Extractor;
use model::video_id::VideoId;

use crate::accounts::{NOT_ENABLED, authenticate};
use crate::api_error::ApiError;
use crate::config::ApiState;
use crate::playlists::base::{
    CreatePlaylistResponse, MAX_PLAYLIST_VIDEOS, invalid_request, playlist_name,
};
use crate::playlists::videos::snapshot_videos;

/// Parse a single entry of the import body into (playlist name, raw video ids).
pub(crate) fn import_playlist_parts(
    body: &serde_json::Value,
) -> Result<(String, Vec<String>), ApiError> {
    let (name, videos) = match body {
        serde_json::Value::Object(map) => (
            map.get("playlistName").and_then(serde_json::Value::as_str),
            map.get("videoIds").and_then(serde_json::Value::as_array),
        ),
        serde_json::Value::Array(entries) => {
            let Some(first) = entries.first() else {
                return Err(invalid_request());
            };
            (
                first.get("name").and_then(serde_json::Value::as_str),
                first.get("videos").and_then(serde_json::Value::as_array),
            )
        }
        _ => return Err(invalid_request()),
    };
    let Some(name) = name else {
        return Err(invalid_request());
    };
    let Some(name) = playlist_name(&Some(name.to_owned())) else {
        return Err(invalid_request());
    };
    let Some(videos) = videos else {
        return Err(invalid_request());
    };
    let raw_ids = videos
        .iter()
        .filter_map(serde_json::Value::as_str)
        .map(str::to_owned)
        .collect();
    Ok((name, raw_ids))
}

/// Extract a valid video id from a bare id or a YouTube URL, if present.
pub(crate) fn video_id_from_entry(raw: &str) -> Option<VideoId> {
    if let Ok(id) = VideoId::try_new(raw) {
        return Some(id);
    }
    for (prefix, separators) in [
        ("https://youtu.be/", ['/', '?']),
        ("https://www.youtube.com/watch?v=", ['&', '?']),
    ] {
        if let Some(id) = raw
            .strip_prefix(prefix)
            .and_then(|rest| rest.split(separators).next())
            .and_then(|candidate| VideoId::try_new(candidate).ok())
        {
            return Some(id);
        }
    }
    None
}

pub(crate) async fn import_playlist<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    body: Json<serde_json::Value>,
) -> Result<Json<CreatePlaylistResponse>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let (user, _session) = authenticate(&state, &headers).await?;
    let db = state
        .db
        .as_ref()
        .ok_or_else(|| ApiError::not_found(NOT_ENABLED).user_facing())?;
    let (name, raw_ids) = import_playlist_parts(&body.0)?;
    let video_ids: Vec<VideoId> = raw_ids
        .iter()
        .filter_map(|raw| video_id_from_entry(raw))
        .collect();
    // Checked before the playlist is created: a refused import must not
    // leave an empty playlist behind.
    if video_ids.len() as i64 > MAX_PLAYLIST_VIDEOS {
        return Err(invalid_request());
    }
    let playlist_id = db
        .create_playlist(user.id, &name)
        .await
        .map_err(|_| ApiError::unavailable("playlist storage failed").user_facing())?;
    if !video_ids.is_empty() {
        let snapshots = snapshot_videos(&state.extractor, &video_ids).await;
        db.add_playlist_videos(playlist_id, &snapshots)
            .await
            .map_err(|_| ApiError::unavailable("playlist storage failed").user_facing())?;
    }
    Ok(Json(CreatePlaylistResponse { playlist_id }))
}
