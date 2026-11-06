//! The GET /channel/{id}, GET /user/{name}, GET /@/{handle},
//! GET /nextpage/channel/{id} and GET /channels/tabs endpoints.

use axum::extract::Path;
use axum::extract::Query;
use axum::extract::State;
use axum::response::Json;
use extractor::Extractor;
use model::channel::{Channel, ChannelTabPage, StreamsPage};
use model::search::ContentItem;
use proxy::proxied_url;
use serde::Deserialize;

use crate::api_error::ApiError;
use crate::config::ApiState;
use crate::stream_urls::proxy_content_item;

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
fn valid_channel_id(id: &str) -> bool {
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
    Ok(Json(proxy_channel(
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
    Ok(Json(proxy_channel(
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
    Ok(Json(proxy_channel(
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
    Ok(Json(proxy_page(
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
    Ok(Json(proxy_tab_page(
        page,
        &state.public_url_proxy_base,
        state.hash_secret.as_deref(),
    )))
}

/// Returns a copy of `channel` with its avatar and banner proxied and every
/// related stream proxied.
fn proxy_channel(channel: Channel, proxy_base: &str, hash_secret: Option<&str>) -> Channel {
    let mut channel = channel;
    channel.avatar_url = proxy_image(channel.avatar_url, proxy_base, hash_secret);
    channel.banner_url = proxy_image(channel.banner_url, proxy_base, hash_secret);
    channel.related_streams = proxy_items(channel.related_streams, proxy_base, hash_secret);
    channel
}

/// Returns a copy of `image_url` rewritten to route through the proxy; a URL
/// that `proxied_url` cannot rewrite is kept as-is.
fn proxy_image(
    image_url: Option<String>,
    proxy_base: &str,
    hash_secret: Option<&str>,
) -> Option<String> {
    let url = image_url?;
    Some(proxied_url(proxy_base, &url, hash_secret).unwrap_or(url))
}

/// Returns a copy of `page` with every stream proxied.
fn proxy_page(page: StreamsPage, proxy_base: &str, hash_secret: Option<&str>) -> StreamsPage {
    let mut page = page;
    page.related_streams = proxy_items(page.related_streams, proxy_base, hash_secret);
    page
}

/// Returns a copy of `page` with every content item proxied.
fn proxy_tab_page(
    page: ChannelTabPage,
    proxy_base: &str,
    hash_secret: Option<&str>,
) -> ChannelTabPage {
    let mut page = page;
    page.content = proxy_items(page.content, proxy_base, hash_secret);
    page
}

/// Returns `items` with every item's image proxied.
fn proxy_items(
    items: Vec<ContentItem>,
    proxy_base: &str,
    hash_secret: Option<&str>,
) -> Vec<ContentItem> {
    items
        .into_iter()
        .map(|item| proxy_content_item(item, proxy_base, hash_secret))
        .collect()
}
