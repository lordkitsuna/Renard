//! Piped-compatible user playlist management.

use std::sync::Arc;
use std::time::Duration;

use axum::Json;
use axum::extract::State;
use axum::http::HeaderMap;
use db::PlaylistVideoInput;
use extractor::Extractor;
use model::video_id::VideoId;
use tokio::sync::Semaphore;
use uuid::Uuid;

use crate::accounts::{MessageResponse, NOT_ENABLED, authenticate};
use crate::api_error::ApiError;
use crate::config::ApiState;

const INVALID_REQUEST: &str = "Invalid request sent.";
const PLAYLIST_NOT_FOUND: &str = "Playlist not found.";
const MAX_NAME_LENGTH: usize = 100;
const MAX_DESCRIPTION_LENGTH: usize = 1000;
pub(crate) const MAX_PLAYLIST_VIDEOS: i64 = 5000;
const SNAPSHOT_CONCURRENCY: usize = 6;
const SNAPSHOT_TIMEOUT: Duration = Duration::from_secs(4);

fn playlist_not_found() -> ApiError {
    ApiError::not_found(PLAYLIST_NOT_FOUND).user_facing()
}

fn invalid_request() -> ApiError {
    ApiError::invalid_request(INVALID_REQUEST).user_facing()
}

/// The playlist id from the request body, after checking ownership.
async fn owned_playlist_id(
    db: &db::Db,
    user_id: Uuid,
    playlist_id: Option<&str>,
) -> Result<Uuid, ApiError> {
    let playlist_id = playlist_id
        .and_then(|id| Uuid::parse_str(id).ok())
        .ok_or_else(invalid_request)?;
    let owned = db
        .playlist_exists_for_user(user_id, playlist_id)
        .await
        .map_err(|_| ApiError::unavailable("playlist lookup failed").user_facing())?;
    if !owned {
        return Err(playlist_not_found());
    }
    Ok(playlist_id)
}

pub(crate) fn playlist_name(name: &Option<String>) -> Option<String> {
    name.as_ref().and_then(|name| {
        let name = name.trim();
        (1..=MAX_NAME_LENGTH)
            .contains(&name.chars().count())
            .then(|| name.to_owned())
    })
}

pub(crate) fn playlist_description(description: &Option<String>) -> Option<String> {
    description
        .as_deref()
        .map(str::trim)
        .filter(|description| description.chars().count() <= MAX_DESCRIPTION_LENGTH)
        .map(str::to_owned)
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CreatePlaylistRequest {
    #[serde(default)]
    name: Option<String>,
}

/// Create a new empty playlist.
pub(crate) async fn create_playlist<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    body: Json<CreatePlaylistRequest>,
) -> Result<Json<CreatePlaylistResponse>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let (user, _session) = authenticate(&state, &headers).await?;
    let Some(name) = playlist_name(&body.name) else {
        return Err(invalid_request());
    };
    let playlist_id = state
        .db
        .as_ref()
        .ok_or_else(|| ApiError::not_found(NOT_ENABLED).user_facing())?
        .create_playlist(user.id, &name)
        .await
        .map_err(|_| ApiError::unavailable("playlist storage failed").user_facing())?;
    Ok(Json(CreatePlaylistResponse { playlist_id }))
}

#[derive(serde::Serialize)]
pub(crate) struct CreatePlaylistResponse {
    #[serde(rename = "playlistId")]
    playlist_id: Uuid,
}

#[derive(serde::Serialize)]
pub(crate) struct PlaylistItem {
    id: Uuid,
    name: String,
    #[serde(rename = "shortDescription")]
    short_description: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    thumbnail: Option<String>,
    videos: i64,
}

/// List the user's playlists, oldest first.
pub(crate) async fn user_playlists<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
) -> Result<Json<Vec<PlaylistItem>>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let (user, _session) = authenticate(&state, &headers).await?;
    let db = state
        .db
        .as_ref()
        .ok_or_else(|| ApiError::not_found(NOT_ENABLED).user_facing())?;
    let playlists = db
        .list_playlists(user.id)
        .await
        .map_err(|_| ApiError::unavailable("playlist lookup failed").user_facing())?;
    let items = playlists
        .into_iter()
        .map(|playlist| PlaylistItem {
            id: playlist.id,
            name: playlist.name,
            short_description: playlist.description,
            thumbnail: playlist.thumbnail,
            videos: playlist.video_count,
        })
        .collect();
    Ok(Json(items))
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RenamePlaylistRequest {
    #[serde(default)]
    playlist_id: Option<String>,
    #[serde(default)]
    name: Option<String>,
}

/// Rename a playlist.
pub(crate) async fn rename_playlist<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    body: Json<RenamePlaylistRequest>,
) -> Result<Json<MessageResponse>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let (user, _session) = authenticate(&state, &headers).await?;
    let db = state
        .db
        .as_ref()
        .ok_or_else(|| ApiError::not_found(NOT_ENABLED).user_facing())?;
    let playlist_id = owned_playlist_id(db, user.id, body.playlist_id.as_deref()).await?;
    let Some(name) = playlist_name(&body.name) else {
        return Err(invalid_request());
    };
    db.rename_playlist(user.id, playlist_id, &name)
        .await
        .map_err(|_| ApiError::unavailable("playlist storage failed").user_facing())?;
    Ok(Json(MessageResponse {
        message: "ok".to_string(),
    }))
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DeletePlaylistRequest {
    #[serde(default)]
    playlist_id: Option<String>,
}

/// Delete a playlist and its videos.
pub(crate) async fn delete_playlist<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    body: Json<DeletePlaylistRequest>,
) -> Result<Json<MessageResponse>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let (user, _session) = authenticate(&state, &headers).await?;
    let db = state
        .db
        .as_ref()
        .ok_or_else(|| ApiError::not_found(NOT_ENABLED).user_facing())?;
    let playlist_id = owned_playlist_id(db, user.id, body.playlist_id.as_deref()).await?;
    db.delete_playlist(user.id, playlist_id)
        .await
        .map_err(|_| ApiError::unavailable("playlist storage failed").user_facing())?;
    Ok(Json(MessageResponse {
        message: "ok".to_string(),
    }))
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DescriptionPlaylistRequest {
    #[serde(default)]
    playlist_id: Option<String>,
    #[serde(default)]
    description: Option<String>,
}

/// Set a playlist description.
pub(crate) async fn set_description<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    body: Json<DescriptionPlaylistRequest>,
) -> Result<Json<MessageResponse>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let (user, _session) = authenticate(&state, &headers).await?;
    let db = state
        .db
        .as_ref()
        .ok_or_else(|| ApiError::not_found(NOT_ENABLED).user_facing())?;
    let playlist_id = owned_playlist_id(db, user.id, body.playlist_id.as_deref()).await?;
    let Some(description) = playlist_description(&body.description) else {
        return Err(invalid_request());
    };
    db.set_playlist_description(user.id, playlist_id, &description)
        .await
        .map_err(|_| ApiError::unavailable("playlist storage failed").user_facing())?;
    Ok(Json(MessageResponse {
        message: "ok".to_string(),
    }))
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AddVideosRequest {
    #[serde(default)]
    playlist_id: Option<String>,
    #[serde(default)]
    video_id: Option<String>,
    #[serde(default)]
    video_ids: Option<Vec<String>>,
}

fn add_video_ids(body: &AddVideosRequest) -> Vec<String> {
    let mut ids = Vec::new();
    if let Some(id) = &body.video_id {
        ids.push(id.clone());
    }
    if let Some(many) = &body.video_ids {
        ids.extend(many.iter().cloned());
    }
    ids
}

pub(crate) fn valid_video_ids(raw: &[String]) -> Result<Vec<VideoId>, ApiError> {
    let mut ids = Vec::with_capacity(raw.len());
    for id in raw {
        ids.push(VideoId::try_new(id).map_err(|_| invalid_request())?);
    }
    Ok(ids)
}

pub(crate) async fn snapshot_videos<E>(
    extractor: &Arc<E>,
    video_ids: &[VideoId],
) -> Vec<PlaylistVideoInput>
where
    E: Extractor + Send + Sync + 'static,
{
    let semaphore = Arc::new(Semaphore::new(SNAPSHOT_CONCURRENCY));
    let mut handles = Vec::with_capacity(video_ids.len());
    for video in video_ids {
        let extractor = Arc::clone(extractor);
        let semaphore = Arc::clone(&semaphore);
        let video = video.clone();
        handles.push(tokio::spawn(async move {
            let permit = match semaphore.acquire_owned().await {
                Ok(permit) => permit,
                Err(_) => return snapshot_fallback(&video),
            };
            let result = tokio::time::timeout(SNAPSHOT_TIMEOUT, extractor.streams(&video)).await;
            drop(permit);
            match result {
                Ok(Ok(streams)) => PlaylistVideoInput {
                    video_id: video.as_str().to_owned(),
                    title: streams.title,
                    uploader_name: streams.uploader,
                    uploader_url: streams.uploader_url,
                    thumbnail_url: streams.thumbnail_url,
                    duration: Some(streams.duration),
                },
                _ => snapshot_fallback(&video),
            }
        }));
    }
    let mut inputs = Vec::with_capacity(handles.len());
    for (video, handle) in video_ids.iter().zip(handles) {
        let snapshot = handle.await.unwrap_or_else(|_| snapshot_fallback(video));
        inputs.push(snapshot);
    }
    inputs
}

fn snapshot_fallback(video: &VideoId) -> PlaylistVideoInput {
    PlaylistVideoInput {
        video_id: video.as_str().to_owned(),
        title: None,
        uploader_name: None,
        uploader_url: None,
        thumbnail_url: None,
        duration: None,
    }
}

pub(crate) async fn add_videos<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    body: Json<AddVideosRequest>,
) -> Result<Json<MessageResponse>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let (user, _session) = authenticate(&state, &headers).await?;
    let db = state
        .db
        .as_ref()
        .ok_or_else(|| ApiError::not_found(NOT_ENABLED).user_facing())?;
    let playlist_id = owned_playlist_id(db, user.id, body.playlist_id.as_deref()).await?;
    let raw_ids = add_video_ids(&body);
    if raw_ids.is_empty() {
        return Err(invalid_request());
    }
    let video_ids = valid_video_ids(&raw_ids)?;
    let current = db
        .playlist_video_count(playlist_id)
        .await
        .map_err(|_| ApiError::unavailable("playlist lookup failed").user_facing())?;
    if current + video_ids.len() as i64 > MAX_PLAYLIST_VIDEOS {
        return Err(invalid_request());
    }
    let snapshots = snapshot_videos(&state.extractor, &video_ids).await;
    db.add_playlist_videos(playlist_id, &snapshots)
        .await
        .map_err(|_| ApiError::unavailable("playlist storage failed").user_facing())?;
    Ok(Json(MessageResponse {
        message: "ok".to_string(),
    }))
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RemoveVideoRequest {
    #[serde(default)]
    playlist_id: Option<String>,
    #[serde(default)]
    index: Option<i64>,
}

pub(crate) async fn remove_video<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    body: Json<RemoveVideoRequest>,
) -> Result<Json<MessageResponse>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let (user, _session) = authenticate(&state, &headers).await?;
    let db = state
        .db
        .as_ref()
        .ok_or_else(|| ApiError::not_found(NOT_ENABLED).user_facing())?;
    let playlist_id = owned_playlist_id(db, user.id, body.playlist_id.as_deref()).await?;
    let Some(index) = body.index else {
        return Err(invalid_request());
    };
    let removed = db
        .remove_playlist_video_at(playlist_id, index)
        .await
        .map_err(|_| ApiError::unavailable("playlist storage failed").user_facing())?;
    if !removed {
        return Err(invalid_request());
    }
    Ok(Json(MessageResponse {
        message: "ok".to_string(),
    }))
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ClearPlaylistRequest {
    #[serde(default)]
    playlist_id: Option<String>,
}

pub(crate) async fn clear_playlist<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    body: Json<ClearPlaylistRequest>,
) -> Result<Json<MessageResponse>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let (user, _session) = authenticate(&state, &headers).await?;
    let db = state
        .db
        .as_ref()
        .ok_or_else(|| ApiError::not_found(NOT_ENABLED).user_facing())?;
    let playlist_id = owned_playlist_id(db, user.id, body.playlist_id.as_deref()).await?;
    db.clear_playlist(playlist_id)
        .await
        .map_err(|_| ApiError::unavailable("playlist storage failed").user_facing())?;
    Ok(Json(MessageResponse {
        message: "ok".to_string(),
    }))
}

/// Parse a single entry of the import body into (playlist name, raw video ids).
fn import_playlist_parts(body: &serde_json::Value) -> Result<(String, Vec<String>), ApiError> {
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
fn video_id_from_entry(raw: &str) -> Option<VideoId> {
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
    let playlist_id = db
        .create_playlist(user.id, &name)
        .await
        .map_err(|_| ApiError::unavailable("playlist storage failed").user_facing())?;
    let video_ids: Vec<VideoId> = raw_ids
        .iter()
        .filter_map(|raw| video_id_from_entry(raw))
        .collect();
    if !video_ids.is_empty() {
        if video_ids.len() as i64 > MAX_PLAYLIST_VIDEOS {
            return Err(invalid_request());
        }
        let snapshots = snapshot_videos(&state.extractor, &video_ids).await;
        db.add_playlist_videos(playlist_id, &snapshots)
            .await
            .map_err(|_| ApiError::unavailable("playlist storage failed").user_facing())?;
    }
    Ok(Json(CreatePlaylistResponse { playlist_id }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playlist_name_trims_and_rejects_invalid() {
        assert_eq!(
            playlist_name(&Some("  my playlist  ".to_owned())).as_deref(),
            Some("my playlist")
        );
        assert_eq!(playlist_name(&Some("   ".to_owned())), None);
        assert_eq!(playlist_name(&None), None);
        assert_eq!(playlist_name(&Some("a".repeat(101))), None);
        assert_eq!(
            playlist_name(&Some("a".repeat(100))).map(|s| s.len()),
            Some(100)
        );
    }

    #[test]
    fn playlist_description_rejects_too_long() {
        assert_eq!(
            playlist_description(&Some("a".repeat(1000))).map(|s| s.len()),
            Some(1000)
        );
        assert_eq!(playlist_description(&Some("a".repeat(1001))), None);
        assert_eq!(playlist_description(&None), None);
    }

    #[test]
    fn create_playlist_response_uses_piped_field_names() {
        let response = CreatePlaylistResponse {
            playlist_id: Uuid::parse_str("00000000-0000-0000-0000-000000000000").unwrap(),
        };
        let value = serde_json::to_value(response).unwrap();
        assert!(value.get("playlistId").is_some());
    }

    #[test]
    fn playlist_item_uses_piped_field_names() {
        let item = PlaylistItem {
            id: Uuid::parse_str("00000000-0000-0000-0000-000000000000").unwrap(),
            name: "n".to_owned(),
            short_description: "d".to_owned(),
            thumbnail: None,
            videos: 0,
        };
        let value = serde_json::to_value(item).unwrap();
        assert!(value.get("shortDescription").is_some());
        assert!(value.get("videos").is_some());
        assert!(value.get("thumbnail").is_none());
    }

    #[test]
    fn import_playlist_parses_object_form() {
        let body = serde_json::json!({
            "playlistName": "  mine  ",
            "videoIds": ["aBcDeFgHiJk", "x"]
        });
        let (name, ids) = import_playlist_parts(&body).unwrap();
        assert_eq!(name, "mine");
        assert_eq!(ids, vec!["aBcDeFgHiJk".to_owned(), "x".to_owned()]);
    }

    #[test]
    fn import_playlist_parses_array_form() {
        let body = serde_json::json!([
            {"name": "imported", "videos": ["aBcDeFgHiJk"]},
            {"name": "ignored", "videos": ["kIjGhFeDcBa"]}
        ]);
        let (name, ids) = import_playlist_parts(&body).unwrap();
        assert_eq!(name, "imported");
        assert_eq!(ids, vec!["aBcDeFgHiJk".to_owned()]);
    }

    #[test]
    fn import_playlist_rejects_missing_name_or_videos() {
        assert!(import_playlist_parts(&serde_json::json!({"videoIds": []})).is_err());
        assert!(import_playlist_parts(&serde_json::json!({"playlistName": "n"})).is_err());
        assert!(import_playlist_parts(&serde_json::json!([])).is_err());
        assert!(import_playlist_parts(&serde_json::json!("nope")).is_err());
    }

    #[test]
    fn video_id_from_entry_extracts_bare_and_urls() {
        assert!(video_id_from_entry("aBcDeFgHiJk").is_some());
        assert!(video_id_from_entry("https://youtu.be/aBcDeFgHiJk?si=zzz").is_some());
        assert!(video_id_from_entry("https://www.youtube.com/watch?v=aBcDeFgHiJk&t=30s").is_some());
        assert!(video_id_from_entry("not a video").is_none());
        assert!(video_id_from_entry("https://youtu.be/").is_none());
    }
}
