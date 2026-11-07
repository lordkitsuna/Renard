//! The GET /comments/{videoId} and GET /nextpage/comments/{videoId} endpoints.

use axum::extract::Path;
use axum::extract::Query;
use axum::extract::State;
use axum::response::Json;
use extractor::Extractor;
use model::comments::CommentsPage;
use model::video_id::VideoId;
use serde::Deserialize;

use crate::api_error::ApiError;
use crate::config::ApiState;

/// The query parameters of GET /nextpage/comments/{videoId}; `None` when the
/// parameter is missing.
#[derive(Deserialize)]
pub struct CommentNextParams {
    pub nextpage: Option<String>,
}

/// The GET /comments/{videoId} handler: fetches the first page of the video's
/// comments and returns it with every author avatar proxied.
pub async fn comments<E>(
    State(state): State<ApiState<E>>,
    Path(video_id): Path<String>,
) -> Result<Json<CommentsPage>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let video_id =
        VideoId::try_new(&video_id).map_err(|_| ApiError::invalid_request("invalid video ID"))?;
    let page = state.extractor.comments(&video_id).await?;
    Ok(Json(crate::proxy_images::proxy_comments_page(
        page,
        &state.public_url_proxy_base,
        state.hash_secret.as_deref(),
    )))
}

/// The GET /nextpage/comments/{videoId} handler: fetches the next page of
/// comments (a comment's replies use the same route) encoded in `nextpage`,
/// with every author avatar proxied.
pub async fn comments_next<E>(
    State(state): State<ApiState<E>>,
    Path(video_id): Path<String>,
    Query(params): Query<CommentNextParams>,
) -> Result<Json<CommentsPage>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let video_id =
        VideoId::try_new(&video_id).map_err(|_| ApiError::invalid_request("invalid video ID"))?;
    let nextpage = params
        .nextpage
        .filter(|nextpage| !nextpage.is_empty())
        .ok_or_else(|| ApiError::invalid_request("nextpage is a required parameter"))?;
    let page = state.extractor.comments_next(&video_id, &nextpage).await?;
    Ok(Json(crate::proxy_images::proxy_comments_page(
        page,
        &state.public_url_proxy_base,
        state.hash_secret.as_deref(),
    )))
}
