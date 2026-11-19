//! The GET /rss/playlists/{playlistId} endpoint: the RSS 2.0 feed of a
//! public YouTube playlist.

use axum::extract::Path;
use axum::extract::State;
use axum::response::Response;
use extractor::Extractor;

use crate::api_error::ApiError;
use crate::config::ApiState;
use crate::feed_rss::rss_playlist_feed;

/// The GET /rss/playlists/{id} handler: fetches the public playlist and
/// returns its RSS 2.0 feed, with the same content type and cache control
/// upstream uses.
pub async fn playlist_rss<E>(
    State(state): State<ApiState<E>>,
    Path(id): Path<String>,
) -> Result<Response, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    if id.is_empty() {
        return Err(ApiError::invalid_request(
            "playlistId is a required parameter",
        ));
    }
    let playlist = state.extractor.playlist(&id).await?;
    Ok(rss_playlist_feed(
        &playlist,
        &id,
        &state.public_url_proxy_base,
    ))
}
