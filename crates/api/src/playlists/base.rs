//! Shared playlist helpers and the create/list routes.

use axum::Json;
use axum::extract::State;
use axum::http::HeaderMap;
use extractor::Extractor;
use uuid::Uuid;

use crate::accounts::{NOT_ENABLED, authenticate};
use crate::api_error::ApiError;
use crate::config::ApiState;
use crate::proxy_images::proxy_image;

const INVALID_REQUEST: &str = "Invalid request sent.";
const PLAYLIST_NOT_FOUND: &str = "Playlist not found.";
const MAX_NAME_LENGTH: usize = 100;
const MAX_DESCRIPTION_LENGTH: usize = 1000;
pub(crate) const MAX_PLAYLIST_VIDEOS: i64 = 5000;

pub(crate) fn playlist_not_found() -> ApiError {
    ApiError::not_found(PLAYLIST_NOT_FOUND).user_facing()
}

pub(crate) fn invalid_request() -> ApiError {
    ApiError::invalid_request(INVALID_REQUEST).user_facing()
}

/// The refusal of a new playlist beyond [`db::MAX_USER_PLAYLISTS`].
pub(crate) const PLAYLIST_LIMIT: &str = "You have reached the limit of 200 playlists.";

/// The answer to a failed playlist creation: the limit is a 400 with
/// [`PLAYLIST_LIMIT`] (the body keeps the Piped error shape), anything
/// else a storage failure.
pub(crate) fn create_failure(error: &db::DbError) -> ApiError {
    match error {
        db::DbError::LimitReached(_) => ApiError::invalid_request(PLAYLIST_LIMIT).user_facing(),
        _ => ApiError::unavailable("playlist storage failed").user_facing(),
    }
}

/// The playlist id from the request body, after checking ownership.
pub(crate) async fn owned_playlist_id(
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
        .map_err(|error| create_failure(&error))?;
    Ok(Json(CreatePlaylistResponse { playlist_id }))
}

#[derive(serde::Serialize)]
pub(crate) struct CreatePlaylistResponse {
    #[serde(rename = "playlistId")]
    pub(crate) playlist_id: Uuid,
}

#[derive(serde::Serialize)]
pub(crate) struct PlaylistItem {
    pub(crate) id: Uuid,
    pub(crate) name: String,
    #[serde(rename = "shortDescription")]
    pub(crate) short_description: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) thumbnail: Option<String>,
    pub(crate) videos: i64,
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
            thumbnail: proxy_image(
                playlist.thumbnail,
                &state.public_url_proxy_base,
                state.hash_secret.as_deref(),
            ),
            videos: playlist.video_count,
        })
        .collect();
    Ok(Json(items))
}
