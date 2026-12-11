//! The GET /streams/{videoId} endpoint.

use axum::extract::Path;
use axum::extract::State;
use axum::response::Json;

use extractor::Extractor;
use model::streams::Streams;
use model::video_id::VideoId;
use relay::dislikes_from_rating;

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
    // Piped starts the RYD fetch concurrently with the extractor; we only use
    // it to fill a missing dislike count. When disabled, never start it.
    let ryd_handle = if state.ryd.enabled() {
        let ryd = std::sync::Arc::clone(&state.ryd);
        let id = video_id.as_str().to_string();
        Some(tokio::spawn(async move { ryd.rating(&id).await }))
    } else {
        None
    };
    let mut streams = Box::pin(state.extractor.streams(&video_id)).await?;
    // rustypipe never fills `category`, and LibreTube reads it without a null
    // check; hand out an empty string rather than null.
    streams.category.get_or_insert_with(String::new);
    // When the extractor has no dislike count but a like count, estimate
    // dislikes from the RYD rating. Dropping the handle (not awaiting it)
    // cancels the in-flight request.
    if streams.dislikes < 0
        && streams.likes >= 0
        && let Some(handle) = ryd_handle
        && let Ok(Some(rating)) = handle.await
        && let Some(dislikes) = dislikes_from_rating(streams.likes, rating)
    {
        streams.dislikes = dislikes;
    }
    let streams = proxy_streams(
        streams,
        &state.public_url_proxy_base,
        state.hash_secret.as_deref(),
    );
    let streams = with_sabr_dash(streams, &state, &video_id);
    Ok(Json(streams))
}

/// For a video whose only adaptive formats are SABR ones (no plain
/// streams to hand out) — or for every video when `prefer_sabr` is set —
/// point the Piped `dash` field at our own manifest route, which serves
/// the SABR-backed MPD. Nothing SABR-specific ever enters the JSON: no
/// session data, no segment URLs, just the manifest path. Plain streams,
/// when they exist, stay exactly as the extractor produced them.
pub(crate) fn with_sabr_dash<E>(
    mut streams: Streams,
    state: &ApiState<E>,
    video_id: &VideoId,
) -> Streams {
    if streams.livestream {
        return streams;
    }
    let plain_empty = streams.video_streams.is_empty() && streams.audio_streams.is_empty();
    let sabr_possible = streams.server_abr_streaming_url.is_some();
    if (plain_empty && sabr_possible) || state.sabr.prefer_sabr() {
        streams.dash = Some(format!(
            "{}/x/dash/{}.mpd",
            state.public_url,
            video_id.as_str()
        ));
    }
    streams
}
