//! The GET /streams/{videoId} endpoint.

use axum::extract::Path;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, header};
use axum::response::{IntoResponse, Json, Response};

use extractor::Extractor;
use model::streams::Streams;
use model::video_id::VideoId;
use relay::dislikes_from_rating;

use crate::api_error::ApiError;
use crate::config::ApiState;
use crate::stream_urls::proxy_streams;

/// The GET /streams/{videoId} handler: fetches the stream metadata through the
/// extractor and returns it with every media and image URL proxied.
///
/// A signed-in viewer whose session the keeper holds (or who saved
/// cookies, after a guest wall) gets their own answer, marked
/// `private, no-store`; every answer varies on the credentials, so a shared
/// cache never hands one viewer's answer to another.
pub async fn streams<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    Path(video_id): Path<String>,
) -> Result<Response, ApiError>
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
    let viewer = match crate::viewer_streams::viewer_streams(&state, &headers, &video_id).await {
        Ok(viewer) => viewer,
        Err(error) => {
            // fix-ryd-abort: a dropped handle would let the fetch run on.
            if let Some(handle) = &ryd_handle {
                handle.abort();
            }
            return Err(error.into());
        }
    };
    let mut streams = viewer.streams;
    // rustypipe never fills `category`, and LibreTube reads it without a null
    // check; hand out an empty string rather than null.
    streams.category.get_or_insert_with(String::new);
    // When the extractor has no dislike count but a like count, estimate
    // dislikes from the RYD rating. Otherwise the fetch is aborted: a
    // dropped tokio handle would let it run on (fix-ryd-abort). The request
    // may already have left by then; `ryd_enabled = false` is the way to
    // never ask RYD.
    if let Some(handle) = ryd_handle {
        if streams.dislikes < 0 && streams.likes >= 0 {
            if let Ok(Some(rating)) = handle.await
                && let Some(dislikes) = dislikes_from_rating(streams.likes, rating)
            {
                streams.dislikes = dislikes;
            }
        } else {
            handle.abort();
        }
    }
    let streams = proxy_streams(
        streams,
        &state.public_url_proxy_base,
        state.hash_secret.as_deref(),
    );
    let streams = with_sabr_dash(streams, &state, &video_id);
    let mut response = Json(streams).into_response();
    let answer = response.headers_mut();
    answer.insert(
        header::VARY,
        HeaderValue::from_static("Cookie, Authorization"),
    );
    if viewer.signed_in {
        answer.insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("private, no-store"),
        );
    }
    Ok(response)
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
    // A muxed link alone (a signed-in answer's itag 18) makes no DASH
    // manifest either (x-streams-viewer).
    let plain_empty = !crate::dash_manifest::has_plain_dash_links(&streams);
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
