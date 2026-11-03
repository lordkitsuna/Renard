//! The GET /streams/{videoId} endpoint.

use axum::extract::Path;
use axum::extract::State;
use axum::response::Json;

use extractor::ExtractError;
use extractor::Extractor;
use model::streams::Streams;
use model::video_id::VideoId;

use crate::api_error::ApiError;
use crate::config::ApiState;
use crate::stream_urls::proxy_streams;

/// The GET /streams/{videoId} handler: fetches the stream metadata through the
/// extractor and returns it with every media and image URL proxied.
pub async fn streams<E>(
    State(state): State<ApiState<E>>,
    Path(video_id): Path<String>,
) -> Result<Json<Streams>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let video_id =
        VideoId::try_new(&video_id).map_err(|_| ApiError::invalid_request("invalid video ID"))?;
    let mut streams = state
        .extractor
        .streams(&video_id)
        .await
        .map_err(map_error)?;
    // rustypipe never fills `category`, and LibreTube reads it without a null
    // check; hand out an empty string rather than null.
    streams.category.get_or_insert_with(String::new);
    let streams = proxy_streams(
        streams,
        &state.public_url_proxy_base,
        state.hash_secret.as_deref(),
    );
    Ok(Json(streams))
}

/// Maps an [`ExtractError`] onto an [`ApiError`].
fn map_error(error: ExtractError) -> ApiError {
    match error {
        ExtractError::NotFound => ApiError::not_found("video not found"),
        ExtractError::Unavailable { reason } => ApiError::unavailable(reason),
        ExtractError::Upstream(_) => ApiError::upstream("upstream error"),
        ExtractError::BadNextPage => ApiError::invalid_request("invalid nextpage"),
    }
}
