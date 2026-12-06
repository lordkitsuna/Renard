//! `GET /clips/{clipId}`: resolves a YouTube clip id to the clipped video,
//! `{"videoId": "..."}` (upstream Piped `resolveClipId`,
//! `StreamHandlers.java:314`). The mapping never changes, so the answer is
//! cached `immutable` (see `cache_control`).

use axum::Json;
use axum::extract::{Path, State};
use extractor::Extractor;
use serde::Serialize;

use crate::api_error::ApiError;
use crate::config::ApiState;

/// The longest clip id accepted (YouTube's are 36 characters).
const MAX_CLIP_ID_LEN: usize = 64;

/// The `GET /clips/{clipId}` answer.
#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ClipTarget {
    /// The clipped video's id.
    pub video_id: String,
}

/// Whether `clip_id` looks like a YouTube clip id (URL-safe base64
/// characters, bounded length) — anything else never reaches YouTube.
pub fn valid_clip_id(clip_id: &str) -> bool {
    !clip_id.is_empty()
        && clip_id.len() <= MAX_CLIP_ID_LEN
        && clip_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

/// `GET /clips/{clipId}`
pub(crate) async fn clips<E>(
    State(state): State<ApiState<E>>,
    Path(clip_id): Path<String>,
) -> Result<Json<ClipTarget>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    if !valid_clip_id(&clip_id) {
        return Err(ApiError::invalid_request("invalid clip ID"));
    }
    let video = Box::pin(state.extractor.resolve_clip(&clip_id)).await?;
    Ok(Json(ClipTarget {
        video_id: video.as_str().to_owned(),
    }))
}

#[cfg(test)]
mod tests {
    use super::valid_clip_id;

    #[test]
    fn clip_ids_are_checked_before_any_request() {
        assert!(valid_clip_id("Ugkx71jS31nwsms_Cc65oi7yXF1mILflhhrO"));
        for bad in [
            "",
            "a/b",
            "a b",
            "x".repeat(65).as_str(),
            "../clip",
            "Ugkx?x=1",
        ] {
            assert!(!valid_clip_id(bad), "{bad:?}");
        }
    }
}
