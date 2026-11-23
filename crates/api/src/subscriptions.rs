//! The subscription routes: subscribe, unsubscribe, the subscribed check,
//! the list (with lazy channel metadata), the import and the
//! unauthenticated list variant.
//!
//! The metadata of a stored channel is a lazy snapshot: rows without a
//! name are resolved through the cached extractor (at most
//! `RESOLVE_CONCURRENCY` fetches at a time, `RESOLVE_TIMEOUT` each) and a
//! successful fetch is persisted. A failed fetch shows the channel id as
//! the name for that response only.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::response::Json;
use serde::Deserialize;
use serde::Serialize;
use uuid::Uuid;

use extractor::Extractor;

use crate::accounts::{MessageResponse, NOT_ENABLED, authenticate};
use crate::api_error::ApiError;
use crate::config::ApiState;

const INVALID_REQUEST: &str = "Invalid request sent.";
const SERVICE: &str = "youtube";
const MAX_IMPORT_IDS: usize = 10_000;
const MAX_UNAUTHENTICATED_IDS: usize = 500;
const RESOLVE_CONCURRENCY: usize = 4;
const RESOLVE_TIMEOUT: Duration = Duration::from_secs(3);

/// A YouTube channel id: 24 ASCII characters, alphanumeric or `_`/`-`,
/// starting with `UC`.
pub(crate) fn is_valid_channel_id(channel_id: &str) -> bool {
    let bytes = channel_id.as_bytes();
    bytes.len() == 24
        && bytes.starts_with(b"UC")
        && bytes
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(*byte, b'_' | b'-'))
}

/// The JSON body of /subscribe and /unsubscribe.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChannelIdBody {
    channel_id: Option<String>,
}

/// The `channelId` query of /subscribed.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SubscribedQuery {
    channel_id: Option<String>,
}

/// The response of /subscribed.
#[derive(Serialize)]
pub(crate) struct SubscribedResponse {
    subscribed: bool,
}

/// The response item of /subscriptions and /subscriptions/unauthenticated.
#[derive(Debug, PartialEq, Serialize)]
pub(crate) struct SubscriptionResponse {
    url: String,
    name: String,
    avatar: Option<String>,
    verified: bool,
}

/// The `override` query flag of /import.
#[derive(Deserialize)]
pub(crate) struct ImportQuery {
    #[serde(default)]
    r#override: bool,
}

/// The `channels` query of /subscriptions/unauthenticated.
#[derive(Deserialize)]
pub(crate) struct ChannelsQuery {
    channels: Option<String>,
}

/// The channel id of a /subscribe or /unsubscribe body; missing, blank or
/// unparsable is a 400.
fn channel_id_from_body(body: &Bytes) -> Result<String, ApiError> {
    let parsed: ChannelIdBody = serde_json::from_slice(body)
        .map_err(|_| ApiError::invalid_request(INVALID_REQUEST).user_facing())?;
    let channel_id = parsed
        .channel_id
        .filter(|id| !id.trim().is_empty())
        .ok_or_else(|| ApiError::invalid_request(INVALID_REQUEST).user_facing())?;
    Ok(channel_id.trim().to_string())
}

/// The channel ids of an import or unauthenticated body: a JSON array of
/// more than `max` ids is a 400, invalid ids are skipped silently.
fn channel_ids_from_body(body: &Bytes, max: usize) -> Result<Vec<String>, ApiError> {
    let parsed: Vec<serde_json::Value> = serde_json::from_slice(body)
        .map_err(|_| ApiError::invalid_request(INVALID_REQUEST).user_facing())?;
    if parsed.len() > max {
        return Err(ApiError::invalid_request(INVALID_REQUEST).user_facing());
    }
    let mut ids = Vec::new();
    for value in parsed {
        if let Some(id) = value.as_str() {
            let id = id.trim();
            if is_valid_channel_id(id) {
                ids.push(id.to_string());
            }
        }
    }
    Ok(ids)
}

/// The metadata snapshot of a channel fetched for a subscription row.
struct ResolvedChannel {
    name: String,
    avatar_url: Option<String>,
    verified: bool,
}

/// The metadata of one channel; a failed or timed-out fetch is `None`.
async fn resolve_channel<E>(extractor: &Arc<E>, channel_id: &str) -> Option<ResolvedChannel>
where
    E: Extractor,
{
    let fetched = tokio::time::timeout(RESOLVE_TIMEOUT, extractor.channel(channel_id))
        .await
        .ok()?
        .ok()?;
    Some(ResolvedChannel {
        name: fetched.name.unwrap_or_else(|| channel_id.to_string()),
        avatar_url: fetched.avatar_url,
        verified: fetched.verified,
    })
}

/// The metadata of the given channels, resolved with at most
/// `RESOLVE_CONCURRENCY` fetches in flight; a failure is simply absent.
async fn resolve_channels<E>(
    extractor: &Arc<E>,
    channel_ids: &[String],
) -> HashMap<String, ResolvedChannel>
where
    E: Extractor + Send + Sync + 'static,
{
    let permits = Arc::new(tokio::sync::Semaphore::new(RESOLVE_CONCURRENCY));
    let mut tasks = Vec::with_capacity(channel_ids.len());
    for channel_id in channel_ids {
        let extractor = Arc::clone(extractor);
        let permits = Arc::clone(&permits);
        let channel_id = channel_id.clone();
        tasks.push(tokio::spawn(async move {
            let _permit = permits
                .acquire_owned()
                .await
                .expect("the semaphore is never closed");
            let resolved = resolve_channel(&extractor, &channel_id).await;
            (channel_id, resolved)
        }));
    }
    let mut resolved = HashMap::new();
    for task in tasks {
        if let Ok((channel_id, Some(meta))) = task.await {
            resolved.insert(channel_id, meta);
        }
    }
    resolved
}

/// The response items of the given rows, sorted case-insensitively by
/// display name; an unresolved row falls back to the channel id.
fn build_subscription_items(
    rows: &[db::Subscription],
    resolved: &HashMap<String, ResolvedChannel>,
) -> Vec<SubscriptionResponse> {
    let mut items: Vec<(String, SubscriptionResponse)> = rows
        .iter()
        .map(|row| {
            let meta = resolved.get(&row.channel_id);
            let name = row
                .name
                .clone()
                .or_else(|| meta.map(|meta| meta.name.clone()))
                .unwrap_or_else(|| row.channel_id.clone());
            let avatar = row
                .avatar_url
                .clone()
                .or_else(|| meta.and_then(|meta| meta.avatar_url.clone()));
            let verified = row.verified || meta.is_some_and(|meta| meta.verified);
            let item = SubscriptionResponse {
                url: format!("/channel/{}", row.channel_id),
                name: name.clone(),
                avatar,
                verified,
            };
            (name, item)
        })
        .collect();
    items.sort_by_key(|(left, _)| left.to_lowercase());
    items.into_iter().map(|(_, item)| item).collect()
}

/// Subscribe the account to a channel (idempotent).
pub(crate) async fn subscribe<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<MessageResponse>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let Some(db) = &state.db else {
        return Err(ApiError::not_found(NOT_ENABLED).user_facing());
    };
    let (user, _session) = authenticate(&state, &headers).await?;
    let channel_id = channel_id_from_body(&body)?;
    if !is_valid_channel_id(&channel_id) {
        return Err(ApiError::invalid_request(INVALID_REQUEST).user_facing());
    }
    db.subscribe(user.id, SERVICE, &channel_id)
        .await
        .map_err(|_| ApiError::unavailable("subscription storage failed").user_facing())?;
    Ok(Json(MessageResponse {
        message: "ok".to_string(),
    }))
}

/// Unsubscribe the account from a channel (idempotent).
pub(crate) async fn unsubscribe<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<MessageResponse>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let Some(db) = &state.db else {
        return Err(ApiError::not_found(NOT_ENABLED).user_facing());
    };
    let (user, _session) = authenticate(&state, &headers).await?;
    let channel_id = channel_id_from_body(&body)?;
    if !is_valid_channel_id(&channel_id) {
        return Err(ApiError::invalid_request(INVALID_REQUEST).user_facing());
    }
    db.unsubscribe(user.id, SERVICE, &channel_id)
        .await
        .map_err(|_| ApiError::unavailable("subscription storage failed").user_facing())?;
    Ok(Json(MessageResponse {
        message: "ok".to_string(),
    }))
}

/// Whether the account is subscribed to the channel.
pub(crate) async fn subscribed<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    query: Query<SubscribedQuery>,
) -> Result<Json<SubscribedResponse>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let Some(db) = &state.db else {
        return Err(ApiError::not_found(NOT_ENABLED).user_facing());
    };
    let (user, _session) = authenticate(&state, &headers).await?;
    let Some(channel_id) = query.channel_id.as_ref().filter(|id| !id.trim().is_empty()) else {
        return Err(ApiError::invalid_request(INVALID_REQUEST).user_facing());
    };
    if !is_valid_channel_id(channel_id) {
        return Err(ApiError::invalid_request(INVALID_REQUEST).user_facing());
    }
    let subscribed = db
        .is_subscribed(user.id, SERVICE, channel_id)
        .await
        .map_err(|_| ApiError::unavailable("subscription lookup failed").user_facing())?;
    Ok(Json(SubscribedResponse { subscribed }))
}

/// The account's subscriptions, with the metadata of unresolved rows
/// resolved lazily and persisted.
pub(crate) async fn subscriptions<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
) -> Result<Json<Vec<SubscriptionResponse>>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let Some(db) = &state.db else {
        return Err(ApiError::not_found(NOT_ENABLED).user_facing());
    };
    let (user, _session) = authenticate(&state, &headers).await?;
    let rows = db
        .list_subscriptions(user.id, SERVICE)
        .await
        .map_err(|_| ApiError::unavailable("subscription lookup failed").user_facing())?;
    let missing: Vec<String> = rows
        .iter()
        .filter(|row| row.name.is_none())
        .map(|row| row.channel_id.clone())
        .collect();
    let resolved = resolve_channels(&state.extractor, &missing).await;
    for (channel_id, meta) in &resolved {
        let _ = db
            .set_subscription_meta(
                user.id,
                SERVICE,
                channel_id,
                &meta.name,
                meta.avatar_url.as_deref(),
                meta.verified,
            )
            .await;
    }
    Ok(Json(build_subscription_items(&rows, &resolved)))
}

/// Import the account's subscriptions from a JSON array of channel ids;
/// `override=true` replaces the existing list.
pub(crate) async fn import<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    query: Query<ImportQuery>,
    body: Bytes,
) -> Result<Json<MessageResponse>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let Some(db) = &state.db else {
        return Err(ApiError::not_found(NOT_ENABLED).user_facing());
    };
    let (user, _session) = authenticate(&state, &headers).await?;
    let ids = channel_ids_from_body(&body, MAX_IMPORT_IDS)?;
    db.import_subscriptions(user.id, SERVICE, &ids, query.r#override)
        .await
        .map_err(|_| ApiError::unavailable("subscription storage failed").user_facing())?;
    Ok(Json(MessageResponse {
        message: "ok".to_string(),
    }))
}

/// The subscriptions of the given channel ids without an account; the list
/// is capped at `MAX_UNAUTHENTICATED_IDS` ids.
async fn unauthenticated_subscriptions<E>(
    state: ApiState<E>,
    channel_ids: Vec<String>,
) -> Result<Json<Vec<SubscriptionResponse>>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    if channel_ids.len() > MAX_UNAUTHENTICATED_IDS {
        return Err(ApiError::invalid_request(INVALID_REQUEST).user_facing());
    }
    let valid: Vec<String> = channel_ids
        .into_iter()
        .filter(|id| is_valid_channel_id(id))
        .collect();
    let resolved = resolve_channels(&state.extractor, &valid).await;
    let mut items: Vec<(String, SubscriptionResponse)> = valid
        .iter()
        .map(|channel_id| {
            let meta = resolved.get(channel_id);
            let name = meta
                .map(|meta| meta.name.clone())
                .unwrap_or_else(|| channel_id.clone());
            let item = SubscriptionResponse {
                url: format!("/channel/{}", channel_id),
                name: name.clone(),
                avatar: meta.and_then(|meta| meta.avatar_url.clone()),
                verified: meta.is_some_and(|meta| meta.verified),
            };
            (name, item)
        })
        .collect();
    items.sort_by_key(|(left, _)| left.to_lowercase());
    Ok(Json(items.into_iter().map(|(_, item)| item).collect()))
}

/// GET /subscriptions/unauthenticated?channels=comma list.
pub(crate) async fn unauthenticated_get<E>(
    State(state): State<ApiState<E>>,
    query: Query<ChannelsQuery>,
) -> Result<Json<Vec<SubscriptionResponse>>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let channel_ids = query
        .channels
        .as_ref()
        .map(|list| {
            list.split(',')
                .map(str::trim)
                .filter(|id| !id.is_empty())
                .map(String::from)
                .collect()
        })
        .unwrap_or_default();
    unauthenticated_subscriptions(state, channel_ids).await
}

/// POST /subscriptions/unauthenticated with a JSON array body.
pub(crate) async fn unauthenticated_post<E>(
    State(state): State<ApiState<E>>,
    body: Bytes,
) -> Result<Json<Vec<SubscriptionResponse>>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let parsed: Vec<serde_json::Value> = serde_json::from_slice(&body)
        .map_err(|_| ApiError::invalid_request(INVALID_REQUEST).user_facing())?;
    if parsed.len() > MAX_UNAUTHENTICATED_IDS {
        return Err(ApiError::invalid_request(INVALID_REQUEST).user_facing());
    }
    let channel_ids: Vec<String> = parsed
        .into_iter()
        .filter_map(|value| {
            value
                .as_str()
                .map(str::trim)
                .filter(|id| !id.is_empty())
                .map(String::from)
        })
        .collect();
    unauthenticated_subscriptions(state, channel_ids).await
}

// ---------------------------------------------------------------------------
// Plain wrappers for the HTML layer: no axum extraction, no db types in the
// return values.
// ---------------------------------------------------------------------------

/// One row of an account's subscriptions: the channel id with the lazily
/// resolved metadata snapshot (a missing name falls back to the id).
#[derive(Debug, Clone)]
pub struct SubscriptionRow {
    pub channel_id: String,
    /// Which service the row belongs to: `"youtube"` or `"twitch"`.
    pub service: String,
    pub name: String,
    pub avatar_url: Option<String>,
    pub verified: bool,
    /// The Twitch login of a Twitch row; `None` for YouTube rows.
    pub handle: Option<String>,
    /// Whether the channel has been gone on enough refresh rounds to be
    /// shown as unavailable.
    pub gone: bool,
    /// Whether a Twitch row's channel is live right now; `false` for YouTube
    /// rows.
    pub live: bool,
}

/// The account's subscriptions: YouTube rows with their lazily resolved
/// metadata, and Twitch follows (no metadata refresh for those).
pub async fn list_user_subscriptions(
    db: &db::Db,
    user_id: Uuid,
) -> Result<Vec<SubscriptionRow>, ApiError> {
    let rows = db
        .list_subscriptions(user_id, SERVICE)
        .await
        .map_err(|_| ApiError::unavailable("subscription lookup failed").user_facing())?;
    let twitch = db
        .list_subscriptions(user_id, "twitch")
        .await
        .map_err(|_| ApiError::unavailable("subscription lookup failed").user_facing())?;
    let ids: Vec<String> = rows.iter().map(|row| row.channel_id.clone()).collect();
    let gone = db
        .gone_channel_ids(&ids)
        .await
        .map_err(|_| ApiError::unavailable("subscription lookup failed").user_facing())?;
    let mut out: Vec<SubscriptionRow> = rows
        .into_iter()
        .map(|row| {
            let name = row.name.unwrap_or_else(|| row.channel_id.clone());
            SubscriptionRow {
                gone: gone.contains(&row.channel_id),
                channel_id: row.channel_id,
                service: SERVICE.to_string(),
                name,
                avatar_url: row.avatar_url,
                verified: row.verified,
                handle: None,
                live: false,
            }
        })
        .collect();
    let twitch_channel_ids: Vec<String> = twitch.iter().map(|row| row.channel_id.clone()).collect();
    let live_channels = db::twitch_live_flags(db.pool(), &twitch_channel_ids)
        .await
        .map_err(|_| ApiError::unavailable("subscription lookup failed").user_facing())?
        .into_iter()
        .map(|row| row.channel_id)
        .collect::<std::collections::HashSet<String>>();
    out.extend(twitch.into_iter().map(|row| {
        let live = live_channels.contains(&row.channel_id);
        let name = row.name.unwrap_or_else(|| row.channel_id.clone());
        SubscriptionRow {
            gone: false,
            channel_id: row.channel_id,
            service: "twitch".to_string(),
            name,
            avatar_url: None,
            verified: false,
            handle: row.handle,
            live,
        }
    }));
    Ok(out)
}

/// Whether the account is subscribed to the channel.
pub async fn is_subscribed(db: &db::Db, user_id: Uuid, channel_id: &str) -> Result<bool, ApiError> {
    db.is_subscribed(user_id, SERVICE, channel_id)
        .await
        .map_err(|_| ApiError::unavailable("subscription lookup failed").user_facing())
}

/// Subscribe the account to the channel; a second call is a no-op.
pub async fn subscribe_user(db: &db::Db, user_id: Uuid, channel_id: &str) -> Result<(), ApiError> {
    db.subscribe(user_id, SERVICE, channel_id)
        .await
        .map_err(|_| ApiError::unavailable("subscription storage failed").user_facing())
}

/// Unsubscribe the account from the channel; a second call is a no-op.
pub async fn unsubscribe_user(
    db: &db::Db,
    user_id: Uuid,
    channel_id: &str,
) -> Result<(), ApiError> {
    db.unsubscribe(user_id, SERVICE, channel_id)
        .await
        .map(|_| ())
        .map_err(|_| ApiError::unavailable("subscription storage failed").user_facing())
}

#[cfg(test)]
#[path = "subscriptions_tests.rs"]
mod tests;
