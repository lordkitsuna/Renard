//! The GET /playlists/{id} and GET /nextpage/playlists/{id} endpoints.

use axum::extract::Path;
use axum::extract::Query;
use axum::extract::State;
use axum::response::Json;
use extractor::Extractor;
use model::channel::StreamsPage;
use model::playlist::Playlist;
use model::search::ContentItem;
use proxy::proxied_url;
use serde::Deserialize;

use crate::api_error::ApiError;
use crate::config::ApiState;
use crate::stream_urls::proxy_content_item;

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
        return Err(ApiError::not_found("user playlists arrive with accounts"));
    }
    let playlist = state.extractor.playlist(&id).await?;
    Ok(Json(proxy_playlist(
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
    let nextpage = params
        .nextpage
        .filter(|nextpage| !nextpage.is_empty())
        .ok_or_else(|| ApiError::invalid_request("nextpage is a required parameter"))?;
    let page = state.extractor.playlist_next(&id, &nextpage).await?;
    Ok(Json(proxy_page(
        page,
        &state.public_url_proxy_base,
        state.hash_secret.as_deref(),
    )))
}

/// Returns a copy of `playlist` with its thumbnail, banner and uploader
/// avatar proxied and every related stream proxied.
fn proxy_playlist(playlist: Playlist, proxy_base: &str, hash_secret: Option<&str>) -> Playlist {
    let mut playlist = playlist;
    playlist.thumbnail_url = proxy_image(playlist.thumbnail_url, proxy_base, hash_secret);
    playlist.banner_url = proxy_image(playlist.banner_url, proxy_base, hash_secret);
    playlist.uploader_avatar = proxy_image(playlist.uploader_avatar, proxy_base, hash_secret);
    playlist.related_streams = proxy_items(playlist.related_streams, proxy_base, hash_secret);
    playlist
}

/// Returns a copy of `image_url` rewritten to route through the proxy; a URL
/// that `proxied_url` cannot rewrite is kept as-is.
fn proxy_image(
    image_url: Option<String>,
    proxy_base: &str,
    hash_secret: Option<&str>,
) -> Option<String> {
    let url = image_url?;
    Some(proxied_url(proxy_base, &url, hash_secret).unwrap_or(url))
}

/// Returns a copy of `page` with every stream proxied.
fn proxy_page(page: StreamsPage, proxy_base: &str, hash_secret: Option<&str>) -> StreamsPage {
    let mut page = page;
    page.related_streams = proxy_items(page.related_streams, proxy_base, hash_secret);
    page
}

/// Returns `items` with every item's image proxied.
fn proxy_items(
    items: Vec<ContentItem>,
    proxy_base: &str,
    hash_secret: Option<&str>,
) -> Vec<ContentItem> {
    items
        .into_iter()
        .map(|item| proxy_content_item(item, proxy_base, hash_secret))
        .collect()
}
