//! The GET /channel/{id}, GET /user/{name}, GET /@/{handle},
//! GET /nextpage/channel/{id} and GET /channels/tabs endpoints.

use axum::extract::Path;
use axum::extract::Query;
use axum::extract::State;
use axum::response::Json;
use extractor::Extractor;
use model::channel::{Channel, ChannelTabPage, StreamsPage};
use serde::Deserialize;

use crate::api_error::ApiError;
use crate::config::ApiState;

/// The query parameters of GET /nextpage/channel/{id}; `None` when the
/// parameter is missing.
#[derive(Deserialize)]
pub struct ChannelNextParams {
    pub nextpage: Option<String>,
}

/// The query parameters of GET /channels/tabs; `None` when a parameter is
/// missing.
#[derive(Deserialize)]
pub struct ChannelTabParams {
    pub data: Option<String>,
    pub nextpage: Option<String>,
}

/// Checks that `id` looks like a YouTube channel ID: "UC" followed by 22
/// alphanumeric or `-`/`_` characters, for 24 characters total.
pub fn valid_channel_id(id: &str) -> bool {
    id.len() == 24
        && id.starts_with("UC")
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

/// The 400 returned for a channel ID that does not look like "UC" plus 22
/// ID characters.
fn invalid_channel_id() -> ApiError {
    ApiError::invalid_request("invalid channel id")
}

/// The GET /channel/{id} handler: fetches the channel and returns it with its
/// avatar, banner and every related stream proxied.
pub async fn channel<E>(
    State(state): State<ApiState<E>>,
    Path(id): Path<String>,
) -> Result<Json<Channel>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    if !valid_channel_id(&id) {
        return Err(invalid_channel_id());
    }
    let channel = state.extractor.channel(&id).await?;
    Ok(Json(crate::proxy_images::proxy_channel(
        channel,
        &state.public_url_proxy_base,
        state.hash_secret.as_deref(),
    )))
}

/// The GET /user/{name} handler: fetches the channel by its legacy user name.
pub async fn user<E>(
    State(state): State<ApiState<E>>,
    Path(name): Path<String>,
) -> Result<Json<Channel>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let channel = state.extractor.channel_by_name(&name).await?;
    Ok(Json(crate::proxy_images::proxy_channel(
        channel,
        &state.public_url_proxy_base,
        state.hash_secret.as_deref(),
    )))
}

/// The GET /@/{handle} handler: fetches the channel by its `@handle`.
pub async fn user_handle<E>(
    State(state): State<ApiState<E>>,
    Path(handle): Path<String>,
) -> Result<Json<Channel>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let channel = state
        .extractor
        .channel_by_name(&format!("@{handle}"))
        .await?;
    Ok(Json(crate::proxy_images::proxy_channel(
        channel,
        &state.public_url_proxy_base,
        state.hash_secret.as_deref(),
    )))
}

/// The GET /nextpage/channel/{id} handler: fetches the next Videos page of
/// the channel, with every stream proxied.
pub async fn channel_next<E>(
    State(state): State<ApiState<E>>,
    Path(id): Path<String>,
    Query(params): Query<ChannelNextParams>,
) -> Result<Json<StreamsPage>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    if !valid_channel_id(&id) {
        return Err(invalid_channel_id());
    }
    let nextpage = params
        .nextpage
        .filter(|nextpage| !nextpage.is_empty())
        .ok_or_else(|| ApiError::invalid_request("nextpage is a required parameter"))?;
    let page = state.extractor.channel_next(&id, &nextpage).await?;
    Ok(Json(crate::proxy_images::proxy_streams_page(
        page,
        &state.public_url_proxy_base,
        state.hash_secret.as_deref(),
    )))
}

/// The GET /channels/tabs handler: fetches a page of the channel tab encoded
/// in `data`, with every item proxied.
pub async fn channel_tab<E>(
    State(state): State<ApiState<E>>,
    Query(params): Query<ChannelTabParams>,
) -> Result<Json<ChannelTabPage>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let data = params
        .data
        .filter(|data| !data.is_empty())
        .ok_or_else(|| ApiError::invalid_request("data is a required parameter"))?;
    let nextpage = params.nextpage.filter(|nextpage| !nextpage.is_empty());
    let page = state
        .extractor
        .channel_tab(&data, nextpage.as_deref())
        .await?;
    Ok(Json(crate::proxy_images::proxy_tab_page(
        page,
        &state.public_url_proxy_base,
        state.hash_secret.as_deref(),
    )))
}
