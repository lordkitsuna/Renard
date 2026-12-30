//! The GET /sponsors/{videoId} endpoint (SponsorBlock relay).

use axum::extract::Path;
use axum::extract::Query;
use axum::extract::State;
use axum::response::Json;
use extractor::Extractor;
use model::video_id::VideoId;
use serde::Deserialize;
use serde_json::Value;

use crate::api_error::ApiError;
use crate::config::ApiState;

/// The query parameters of GET /sponsors/{videoId}; `None` when the
/// parameter is missing.
#[derive(Deserialize)]
pub struct SponsorsParams {
    pub category: Option<String>,
    #[serde(rename = "actionType")]
    pub action_type: Option<String>,
}

/// The most names one `category` or `actionType` list may carry
/// (SponsorBlock knows about a dozen of each). sec-audit: every distinct
/// list is its own relay cache entry and upstream request.
const MAX_NAMES: usize = 32;
/// The longest name accepted in such a list.
const MAX_NAME_CHARS: usize = 40;

/// Parses a `category` or `actionType` query value (a JSON array of
/// strings, at most `MAX_NAMES` names of at most `MAX_NAME_CHARS` chars).
fn parse_name_array(raw: &str, name: &str) -> Result<Vec<String>, ApiError> {
    let names: Vec<String> = serde_json::from_str(raw).map_err(|_| {
        ApiError::invalid_request(format!("{name} must be a JSON array of strings"))
    })?;
    if names.len() > MAX_NAMES || names.iter().any(|one| one.chars().count() > MAX_NAME_CHARS) {
        return Err(ApiError::invalid_request(format!("{name} is too long")));
    }
    Ok(names)
}

/// The GET /sponsors/{videoId} handler: returns the SponsorBlock segments for
/// the video as raw JSON (an empty object when the video has none).
pub async fn sponsors<E>(
    State(state): State<ApiState<E>>,
    Path(video_id): Path<String>,
    Query(params): Query<SponsorsParams>,
) -> Result<Json<Value>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let video_id =
        VideoId::try_new(&video_id).map_err(|_| ApiError::invalid_request("invalid video ID"))?;
    let category = params
        .category
        .filter(|category| !category.trim().is_empty())
        .ok_or_else(|| ApiError::invalid_request("category is a required parameter"))?;
    let categories = parse_name_array(&category, "category")?;
    let action_types = params
        .action_type
        .filter(|action_type| !action_type.trim().is_empty())
        .map(|action_type| parse_name_array(&action_type, "actionType"))
        .transpose()?;
    let segments = state
        .sponsorblock
        .sponsors(video_id.as_str(), &categories, action_types.as_deref())
        .await?;
    Ok(Json(segments))
}
