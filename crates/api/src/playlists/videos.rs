//! The rename, delete, description and video-mutation routes.

use std::sync::Arc;
use std::time::Duration;

use axum::Json;
use axum::extract::State;
use axum::http::HeaderMap;
use db::PlaylistVideoInput;
use extractor::Extractor;
use model::video_id::VideoId;
use tokio::sync::Semaphore;

use crate::accounts::{MessageResponse, NOT_ENABLED, authenticate};
use crate::api_error::ApiError;
use crate::config::ApiState;
use crate::playlists::base::{
    MAX_PLAYLIST_VIDEOS, invalid_request, owned_playlist_id, playlist_description, playlist_name,
};

const SNAPSHOT_CONCURRENCY: usize = 6;
const SNAPSHOT_TIMEOUT: Duration = Duration::from_secs(4);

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
