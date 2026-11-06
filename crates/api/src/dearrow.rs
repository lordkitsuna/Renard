//! The GET /dearrow endpoint (DeArrow relay).

use axum::extract::Query;
use axum::extract::State;
use axum::response::Json;
use extractor::Extractor;
use model::video_id::VideoId;
use proxy::proxied_url;
use serde::Deserialize;
use serde_json::Value;

use crate::api_error::ApiError;
use crate::config::ApiState;

/// The query parameters of GET /dearrow; `None` when the parameter is
/// missing.
#[derive(Deserialize)]
pub struct DeArrowParams {
    #[serde(rename = "videoIds")]
    pub video_ids: Option<String>,
}

/// The GET /dearrow handler: returns DeArrow objects keyed by video id, with
/// every non-original thumbnail proxied.
pub async fn dearrow<E>(
    State(state): State<ApiState<E>>,
    Query(params): Query<DeArrowParams>,
) -> Result<Json<Value>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let raw = params
        .video_ids
        .filter(|video_ids| !video_ids.trim().is_empty())
        .ok_or_else(|| ApiError::invalid_request("videoIds is a required parameter"))?;
    let video_ids: Vec<String> = raw
        .split(',')
        .map(str::trim)
        .filter(|video_id| !video_id.is_empty())
        .map(String::from)
        .collect();
    if video_ids.is_empty() {
        return Err(ApiError::invalid_request(
            "videoIds is a required parameter",
        ));
    }
    for video_id in &video_ids {
        VideoId::try_new(video_id).map_err(|_| ApiError::invalid_request("invalid video ID"))?;
    }
    if video_ids.len() > state.max_dearrow_ids {
        return Err(ApiError::invalid_request("too many videoIds"));
    }
    // The same proxy settings comments.rs hands to `proxy::proxied_url`.
    let rewrite = move |image_url: &str| {
        proxied_url(
            &state.public_url_proxy_base,
            image_url,
            state.hash_secret.as_deref(),
        )
        .unwrap_or_else(|| image_url.to_owned())
    };
    let objects = state.dearrow.dearrow(&video_ids, rewrite).await;
    Ok(Json(Value::Object(objects)))
}
