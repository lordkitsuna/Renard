//! The Piped-compatible subscription route handlers: subscribe, unsubscribe,
//! the subscribed check, the list, the import and the unauthenticated variant.

use axum::body::Bytes;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, HeaderName, header};
use axum::response::Json;

use extractor::Extractor;

use crate::accounts::{MessageResponse, NOT_ENABLED, authenticate};
use crate::api_error::ApiError;
use crate::config::ApiState;
use crate::subscriptions::resolve::{build_subscription_items, resolve_channels};
use crate::subscriptions::types::{
    ChannelsQuery, INVALID_REQUEST, ImportQuery, MAX_IMPORT_IDS, MAX_UNAUTHENTICATED_IDS, SERVICE,
    SubscribedQuery, SubscribedResponse, SubscriptionResponse, channel_id_from_body,
    channel_ids_from_body, is_valid_channel_id,
};

/// The `Cache-Control` of an answer built from the caller's own account:
/// no cache, shared or private, may keep it.
const PER_USER: &str = "private, no-store";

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
) -> Result<([(HeaderName, &'static str); 1], Json<SubscribedResponse>), ApiError>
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
    Ok((
        [(header::CACHE_CONTROL, PER_USER)],
        Json(SubscribedResponse { subscribed }),
    ))
}

/// The account's subscriptions, with the metadata of unresolved rows
/// resolved lazily and persisted.
pub(crate) async fn subscriptions<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
) -> Result<
    (
        [(HeaderName, &'static str); 1],
        Json<Vec<SubscriptionResponse>>,
    ),
    ApiError,
>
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
    Ok((
        [(header::CACHE_CONTROL, PER_USER)],
        Json(build_subscription_items(&rows, &resolved)),
    ))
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
    items.sort_by_cached_key(|(left, _)| left.to_lowercase());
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
