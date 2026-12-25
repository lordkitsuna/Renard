//! A video's streams as the requesting viewer may watch them
//! (fix-kept-streams): a viewer whose YouTube session the keeper holds is
//! fetched as themselves straight away; anyone else as a guest, with one
//! retry as themselves after a guest wall when they saved cookies.
//!
//! The answer to a viewer fetched as themselves is theirs alone: callers
//! must never cache it or serve it to anyone else.

use axum::http::HeaderMap;
use extractor::{ExtractError, Extractor};
use model::VideoId;
use model::streams::Streams;

use crate::config::ApiState;

/// Streams and whose they are.
pub struct ViewerStreams {
    pub streams: Streams,
    /// Fetched with the viewer's own cookies (private to them).
    pub signed_in: bool,
}

/// The streams of `video_id` for the viewer of `headers`.
///
/// # Errors
/// The guest fetch's error when no signed-in fetch applies or it failed
/// too (the viewer sees YouTube's original refusal).
pub async fn viewer_streams<E>(
    state: &ApiState<E>,
    headers: &HeaderMap,
    video_id: &VideoId,
) -> Result<ViewerStreams, ExtractError>
where
    E: Extractor + Send + Sync + 'static,
{
    // A kept session is trusted on its own (sabr-web-4): no guest fetch
    // first, which from a flagged address only meets the bot check.
    if let Some(kept) = crate::x_youtube_cookies::kept_viewer_credentials(state, headers).await
        && let Ok(streams) =
            Box::pin(state.extractor.streams_with_credentials(video_id, &kept)).await
    {
        return Ok(ViewerStreams {
            streams,
            signed_in: true,
        });
    }
    match Box::pin(state.extractor.streams(video_id)).await {
        Ok(streams) => Ok(ViewerStreams {
            streams,
            signed_in: false,
        }),
        Err(error) if error.is_login_wall() && !error.is_age_restricted() => {
            let Some(credentials) =
                crate::x_youtube_cookies::viewer_credentials(state, headers).await
            else {
                return Err(error);
            };
            Box::pin(
                state
                    .extractor
                    .streams_with_credentials(video_id, &credentials),
            )
            .await
            .map(|streams| ViewerStreams {
                streams,
                signed_in: true,
            })
            .map_err(|_| error)
        }
        Err(error) => Err(error),
    }
}
