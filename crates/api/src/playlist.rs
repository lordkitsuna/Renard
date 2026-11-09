//! The GET /playlists/{id} and GET /nextpage/playlists/{id} endpoints.

use axum::extract::Path;
use axum::extract::Query;
use axum::extract::State;
use axum::response::Json;
use extractor::Extractor;
use model::channel::StreamsPage;
use model::playlist::Playlist;
use serde::Deserialize;

use crate::api_error::ApiError;
use crate::config::ApiState;

/// The query parameters of GET /nextpage/playlists/{id}; `None` when the
/// parameter is missing.
#[derive(Deserialize)]
pub struct PlaylistNextParams {
    pub nextpage: Option<String>,
}

/// Checks that `id` is a Piped user playlist UUID: the UUID pattern
/// `[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}`.
fn is_user_playlist_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    if bytes.len() != 36 {
        return false;
    }
    let dash_positions = [8usize, 13, 18, 23];
    bytes.iter().enumerate().all(|(pos, byte)| {
        if dash_positions.contains(&pos) {
            *byte == b'-'
        } else {
            byte.is_ascii_hexdigit()
        }
    })
}

/// The GET /playlists/{id} handler: fetches the playlist and returns it with
/// its thumbnail, banner and uploader avatar and every related stream proxied.
pub async fn playlist<E>(
    State(state): State<ApiState<E>>,
    Path(id): Path<String>,
) -> Result<Json<Playlist>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    if id.is_empty() {
        return Err(ApiError::invalid_request(
            "playlistId is a required parameter",
        ));
    }
    if is_user_playlist_id(&id) {
        return crate::playlists_public::playlist(State(state), Path(id)).await;
    }
    let playlist = state.extractor.playlist(&id).await?;
    Ok(Json(crate::proxy_images::proxy_playlist(
        playlist,
        &state.public_url_proxy_base,
        state.hash_secret.as_deref(),
    )))
}

/// The GET /nextpage/playlists/{id} handler: fetches the next page of the
/// playlist, with every stream proxied.
pub async fn playlist_next<E>(
    State(state): State<ApiState<E>>,
    Path(id): Path<String>,
    Query(params): Query<PlaylistNextParams>,
) -> Result<Json<StreamsPage>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    if is_user_playlist_id(&id) {
        return crate::playlists_public::playlist_next(State(state), Path(id), Query(params)).await;
    }
    let nextpage = params
        .nextpage
        .filter(|nextpage| !nextpage.is_empty())
        .ok_or_else(|| ApiError::invalid_request("nextpage is a required parameter"))?;
    let page = state.extractor.playlist_next(&id, &nextpage).await?;
    Ok(Json(crate::proxy_images::proxy_streams_page(
        page,
        &state.public_url_proxy_base,
        state.hash_secret.as_deref(),
    )))
}
