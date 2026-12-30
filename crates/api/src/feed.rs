//! The Piped-compatible subscription feed routes: a JSON feed and an Atom RSS
//! feed built on demand from the latest uploads of a set of channels.
//!
//! Uploads are fetched through the extractor and kept per channel in an
//! in-memory moka cache (`ChannelFeedCache`, 15 minute TTL); a channel whose
//! fetch fails or times out is skipped, and stays skipped until its cached
//! empty entry expires.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, HeaderValue, header};
use axum::response::{IntoResponse, Json, Response};
use extractor::Extractor;
use model::channel::Channel;
use model::search::ContentItem;
use model::streams::StreamItem;
use serde::Deserialize;

use crate::accounts::{INVALID_SESSION, NOT_ENABLED, authenticate, token_from_headers};
use crate::api_error::ApiError;
use crate::config::ApiState;
use crate::feed_rss::{apply_filter, atom_feed};
use crate::proxy_images::proxy_image;
use crate::subscriptions::is_valid_channel_id;

/// The lifetime of a cached channel's uploads in the feed cache.
const CACHE_TTL: Duration = Duration::from_secs(15 * 60);
/// The maximum number of channels held by the feed cache.
const CACHE_MAX_CHANNELS: u64 = 5000;
/// The per-channel fetch timeout.
const FETCH_TIMEOUT: Duration = Duration::from_secs(4);
/// The number of channels fetched concurrently per feed request.
const FETCH_CONCURRENCY: usize = 6;
/// The maximum items returned by a JSON feed.
const MAX_FEED_ITEMS: usize = 500;
/// The maximum entries of an Atom feed.
const MAX_ATOM_ENTRIES: usize = 100;
/// The maximum channels a single unauthenticated feed request may name.
const MAX_UNAUTHENTICATED_CHANNELS: usize = 500;
/// The service the user's subscription rows are stored under.
const SERVICE: &str = "youtube";

/// The latest uploads per channel id, shared by all feed routes: entries live
/// for `CACHE_TTL` and at most `CACHE_MAX_CHANNELS` channels are held.
#[derive(Clone)]
pub struct ChannelFeedCache {
    cache: moka::future::Cache<String, Arc<Vec<StreamItem>>>,
}

impl ChannelFeedCache {
    /// An empty feed cache.
    pub fn new() -> Self {
        let cache = moka::future::Cache::builder()
            .time_to_live(CACHE_TTL)
            .max_capacity(CACHE_MAX_CHANNELS)
            .build();
        Self { cache }
    }

    /// The latest uploads of `channel_id` (its first page): fetched through
    /// the extractor on a cache miss, with concurrent calls for the same id
    /// sharing one fetch and the fetch bounded by `FETCH_TIMEOUT`. `None`
    /// when the fetch fails, times out or yields no uploads; a failed fetch
    /// is cached as empty until the entry expires.
    pub async fn items<E>(
        &self,
        extractor: &Arc<E>,
        channel_id: &str,
    ) -> Option<Arc<Vec<StreamItem>>>
    where
        E: Extractor + Send + Sync + 'static,
    {
        let extractor = Arc::clone(extractor);
        let items = self
            .cache
            .get_with(channel_id.to_owned(), async move {
                let Ok(Ok(channel)) =
                    tokio::time::timeout(FETCH_TIMEOUT, extractor.channel(channel_id)).await
                else {
                    return Arc::new(Vec::new());
                };
                items_from_channel(channel)
            })
            .await;
        (!items.is_empty()).then_some(items)
    }
}

impl Default for ChannelFeedCache {
    fn default() -> Self {
        Self::new()
    }
}

/// The first page of `channel`'s video list as stream items (other content
/// kinds are skipped).
pub fn items_from_channel(channel: Channel) -> Arc<Vec<StreamItem>> {
    let mut items = Vec::new();
    for content in channel.related_streams {
        if let ContentItem::Stream(item) = content {
            items.push(item);
        }
    }
    Arc::new(items)
}

/// The display data a YouTube channel answer carries, for `channel_meta`
/// (lib-3). Empty strings count as missing.
pub fn channel_meta_of(channel_id: &str, channel: &Channel) -> db::ChannelMetaRow {
    let present = |value: &Option<String>| value.clone().filter(|text| !text.trim().is_empty());
    db::ChannelMetaRow {
        service: "youtube".to_owned(),
        channel_id: channel_id.to_owned(),
        name: present(&channel.name),
        handle: None,
        avatar_url: present(&channel.avatar_url),
        banner_url: present(&channel.banner_url),
        description: present(&channel.description),
    }
}

/// The merged uploads of `channel_ids` (newest first, at most
/// `MAX_FEED_ITEMS` items), skipping channels whose fetch fails or times out.
async fn collect_feed<E>(state: &ApiState<E>, channel_ids: Vec<String>) -> Vec<StreamItem>
where
    E: Extractor + Send + Sync + 'static,
{
    merge_and_sort(fetch_live_pages(state, channel_ids).await, MAX_FEED_ITEMS)
}

/// One page of uploads per successfully fetched channel, in the order of
/// `channel_ids`: concurrent fetches through the shared feed cache, bounded
/// by `FETCH_CONCURRENCY` and `FETCH_TIMEOUT` each.
async fn fetch_live_pages<E>(state: &ApiState<E>, channel_ids: Vec<String>) -> Vec<Vec<StreamItem>>
where
    E: Extractor + Send + Sync + 'static,
{
    let semaphore = Arc::new(tokio::sync::Semaphore::new(FETCH_CONCURRENCY));
    let mut handles = Vec::new();
    for channel_id in channel_ids {
        let cache = state.feed_cache.clone();
        let extractor = Arc::clone(&state.extractor);
        let semaphore = Arc::clone(&semaphore);
        handles.push(tokio::spawn(async move {
            let _permit = semaphore.acquire_owned().await;
            cache
                .items(&extractor, &channel_id)
                .await
                .map(|items| (*items).clone())
        }));
    }
    let mut pages = Vec::new();
    for handle in handles {
        if let Ok(Some(items)) = handle.await {
            pages.push(items);
        }
    }
    pages
}

/// The merged feed: `pages` concatenated in order and stably sorted by
/// `uploaded` (newest first), truncated to `cap` items.
fn merge_and_sort(pages: Vec<Vec<StreamItem>>, cap: usize) -> Vec<StreamItem> {
    let mut merged: Vec<StreamItem> = pages.into_iter().flatten().collect();
    merged.sort_by_key(|item| std::cmp::Reverse(item.uploaded));
    merged.truncate(cap);
    merged
}

/// The valid channel ids of a comma-separated list, trimmed, deduplicated and
/// kept in order.
fn parse_channel_ids(raw: &str) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut ids = Vec::new();
    for part in raw.split(',') {
        let id = part.trim();
        if is_valid_channel_id(id) && seen.insert(id.to_owned()) {
            ids.push(id.to_owned());
        }
    }
    ids
}

/// A copy of `items` with their thumbnails and uploader avatars rewritten to
/// route through the instance's proxy, like the other list routes do.
fn proxy_stream_items(
    items: Vec<StreamItem>,
    proxy_base: &str,
    hash_secret: Option<&str>,
) -> Vec<StreamItem> {
    items
        .into_iter()
        .map(|mut item| {
            item.thumbnail = proxy_image(item.thumbnail, proxy_base, hash_secret);
            item.uploader_avatar = proxy_image(item.uploader_avatar, proxy_base, hash_secret);
            item
        })
        .collect()
}

/// The user behind a feed request: the `authToken` query parameter wins over
/// the Authorization header. A missing token is a 400, an unknown or expired
/// one a 401.
pub(crate) async fn session_user<E>(
    state: &ApiState<E>,
    token: Option<&str>,
    headers: &HeaderMap,
) -> Result<db::User, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let token = token
        .map(str::trim)
        .filter(|token| !token.is_empty())
        .map(str::to_owned)
        .or_else(|| token_from_headers(headers));
    let Some(token) = token else {
        return Err(ApiError::invalid_request("session is a required parameter").user_facing());
    };
    let Ok(value) = axum::http::HeaderValue::from_str(&token) else {
        return Err(ApiError::unauthorized(INVALID_SESSION).user_facing());
    };
    let mut auth_headers = HeaderMap::new();
    auth_headers.insert(header::AUTHORIZATION, value);
    let (user, _session) = authenticate(state, &auth_headers).await?;
    Ok(user)
}

/// The ids of the user's subscribed channels.
pub async fn subscription_ids(db: &db::Db, user: &db::User) -> Result<Vec<String>, ApiError> {
    let subscriptions = db
        .list_subscriptions(user.id, SERVICE)
        .await
        .map_err(|_| ApiError::unavailable("subscription lookup failed").user_facing())?;
    Ok(subscriptions
        .into_iter()
        .map(|subscription| subscription.channel_id)
        .collect())
}

/// The items of a no-account feed request: with a database, the stored
/// items of the channels refreshed within the store window plus the live
/// items of the rest (like the signed-in feed); without one, every channel
/// live. Proxy-rewritten either way.
async fn feed_items<E>(state: &ApiState<E>, ids: Vec<String>) -> Vec<StreamItem>
where
    E: Extractor + Send + Sync + 'static,
{
    if let Some(db) = &state.db {
        return authenticated_feed_items(state, db, ids).await;
    }
    let items = collect_feed(state, ids).await;
    proxy_stream_items(
        items,
        &state.public_url_proxy_base,
        state.hash_secret.as_deref(),
    )
}

/// The items of the user's feed: the stored items of the channels refreshed
/// within the store window plus the live items of every other channel, then
/// the same merge, sort and limit as an all-live feed. Any database error
/// keeps the complete live path. The stored read takes the newest
/// `MAX_FEED_ITEMS` rows of all stored channels together, not that many per
/// channel; items tied at the cut-off may differ from an all-live feed.
pub async fn authenticated_feed_items<E>(
    state: &ApiState<E>,
    db: &db::Db,
    ids: Vec<String>,
) -> Vec<StreamItem>
where
    E: Extractor + Send + Sync + 'static,
{
    let mut pages: Vec<Vec<StreamItem>> = Vec::new();
    let live_ids: Vec<String> =
        match crate::feed_stored::stored_channel_items(db, &ids, MAX_FEED_ITEMS as i64).await {
            Some(feed) => {
                pages.extend(feed.groups.into_iter().map(|group| group.items));
                feed.unserved
            }
            None => ids,
        };
    if !live_ids.is_empty() {
        pages.extend(fetch_live_pages(state, live_ids).await);
    }
    let items = merge_and_sort(pages, MAX_FEED_ITEMS);
    proxy_stream_items(
        items,
        &state.public_url_proxy_base,
        state.hash_secret.as_deref(),
    )
}

/// `GET /feed`: the JSON feed of the user's subscribed channels.
pub(crate) async fn feed<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    Query(params): Query<FeedParams>,
) -> Result<Response, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let Some(db) = &state.db else {
        return Err(ApiError::not_found(NOT_ENABLED).user_facing());
    };
    let user = session_user(&state, params.auth_token.as_deref(), &headers).await?;
    let ids = subscription_ids(db, &user).await?;
    let items = authenticated_feed_items(&state, db, ids).await;
    let mut response = Json(items).into_response();
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    Ok(response)
}

/// `GET /feed/rss`: the Atom feed of the user's subscribed channels.
pub(crate) async fn feed_rss<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    Query(params): Query<FeedRssParams>,
) -> Result<Response, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let Some(db) = &state.db else {
        return Err(ApiError::not_found(NOT_ENABLED).user_facing());
    };
    // decisions-e: a read-only feed token opens this feed (and only this
    // one); any other authToken is a session token, as in Piped.
    let user = match params.auth_token.as_deref().map(str::trim) {
        Some(token) if crate::feed_token::is_feed_token(token) => {
            crate::feed_token::feed_token_user(db, token).await?
        }
        _ => session_user(&state, params.auth_token.as_deref(), &headers).await?,
    };
    let ids = subscription_ids(db, &user).await?;
    if ids.is_empty() {
        return Err(ApiError::invalid_request("No valid channel IDs provided").user_facing());
    }
    let items = authenticated_feed_items(&state, db, ids).await;
    let entries: Vec<StreamItem> = apply_filter(items, params.filter.as_deref())
        .take(MAX_ATOM_ENTRIES)
        .collect();
    if entries.is_empty() {
        return Err(ApiError::invalid_request("No valid channel IDs provided").user_facing());
    }
    let title = format!("Renard feed for {}", user.username);
    let mut response = atom_feed(title, entries, &state.public_url).into_response();
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    Ok(response)
}

/// `GET` or `POST /feed/unauthenticated`: the JSON feed of the requested
/// channels, taken from the `channels` query parameter (GET) or a JSON array
/// body (POST). At most `MAX_UNAUTHENTICATED_CHANNELS` ids; invalid ids are
/// skipped and a feed with no valid channel is an empty list.
pub(crate) async fn unauthenticated<E>(
    State(state): State<ApiState<E>>,
    Query(params): Query<UnauthParams>,
    body: Bytes,
) -> Result<Response, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let ids = if params.channels.is_none() {
        unauthenticated_ids_from_body(&body)?
    } else {
        let channels = params.channels.unwrap_or_default();
        let ids = parse_channel_ids(&channels);
        if ids.len() > MAX_UNAUTHENTICATED_CHANNELS {
            return Err(ApiError::invalid_request("Too many channel IDs").user_facing());
        }
        ids
    };
    let items = feed_items(&state, ids).await;
    let mut response = Json(items).into_response();
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, s-maxage=120"),
    );
    Ok(response)
}

/// The valid channel ids of a JSON array body (the POST variant of the
/// unauthenticated feed), at most `MAX_UNAUTHENTICATED_CHANNELS` of them.
fn unauthenticated_ids_from_body(body: &Bytes) -> Result<Vec<String>, ApiError> {
    let list: Vec<String> = serde_json::from_slice(body)
        .map_err(|_| ApiError::invalid_request("Invalid request sent.").user_facing())?;
    let mut seen = BTreeSet::new();
    let mut ids = Vec::new();
    for id in list {
        let id = id.trim();
        if is_valid_channel_id(id) && seen.insert(id.to_owned()) {
            ids.push(id.to_owned());
        }
    }
    if ids.len() > MAX_UNAUTHENTICATED_CHANNELS {
        return Err(ApiError::invalid_request("Too many channel IDs").user_facing());
    }
    Ok(ids)
}

/// `GET /feed/unauthenticated/rss`: the Atom feed of the requested channels.
pub(crate) async fn unauthenticated_rss<E>(
    State(state): State<ApiState<E>>,
    Query(params): Query<UnauthRssParams>,
) -> Result<Response, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let channels = params.channels.unwrap_or_default();
    let ids = parse_channel_ids(&channels);
    if ids.is_empty() {
        return Err(ApiError::invalid_request("No valid channel IDs provided").user_facing());
    }
    if ids.len() > MAX_UNAUTHENTICATED_CHANNELS {
        return Err(ApiError::invalid_request("Too many channel IDs").user_facing());
    }
    let items = feed_items(&state, ids).await;
    let entries: Vec<StreamItem> = apply_filter(items, params.filter.as_deref())
        .take(MAX_ATOM_ENTRIES)
        .collect();
    if entries.is_empty() {
        return Err(ApiError::invalid_request("No valid channel IDs provided").user_facing());
    }
    let mut response = atom_feed("Renard feed".to_owned(), entries, &state.public_url);
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, s-maxage=120"),
    );
    Ok(response)
}

#[derive(Deserialize)]
pub(crate) struct FeedParams {
    /// The session token; falls back to the Authorization header.
    #[serde(rename = "authToken")]
    auth_token: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct FeedRssParams {
    /// The session token or a feed token (`rft_…`); falls back to the
    /// Authorization header.
    #[serde(rename = "authToken")]
    auth_token: Option<String>,
    /// The content filter: "videos", "shorts" or anything else for all.
    filter: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct UnauthParams {
    /// The comma-separated channel ids (the GET variant).
    channels: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct UnauthRssParams {
    /// The comma-separated channel ids.
    channels: Option<String>,
    /// The content filter: "videos", "shorts" or anything else for all.
    filter: Option<String>,
}

#[cfg(test)]
#[path = "feed_tests.rs"]
mod tests;
