//! The /v1 subscription routes: list, subscribe, single get/rename and
//! unsubscribe. They share the subscription rows of the Piped
//! /subscriptions routes.

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::Json;
use serde::Deserialize;
use serde::Serialize;

use crate::config::ApiState;
use crate::ltsync::error::{LtError, authenticated};
use crate::subscriptions::is_valid_channel_id;

const SERVICE: &str = "youtube";
const INVALID_REQUEST: &str = "Invalid request sent.";
const NOT_SUBSCRIBED: &str = "Not subscribed.";

/// One entry of the GET /v1/subscriptions response; the bare channel id and
/// its legacy url form.
#[derive(Serialize)]
pub(crate) struct LtSubscription {
    id: String,
    url: String,
    name: String,
    avatar: Option<String>,
    verified: bool,
}

/// The Channel objects of the v1 sync routes: the stored channel, shared by
/// the subscription, playlist, watch-history and bookmark responses.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub(crate) struct LtChannel {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) avatar: Option<String>,
    pub(crate) verified: bool,
}

/// The body of POST /v1/subscriptions.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChannelIdBody {
    channel_id: Option<String>,
}

/// The body of PUT /v1/subscriptions/{channelId}.
#[derive(Deserialize)]
struct NameBody {
    name: Option<String>,
}

/// The body of PUT /v1/subscriptions: a full channel.
#[derive(Deserialize)]
struct ChannelBody {
    id: Option<String>,
    name: Option<String>,
    avatar: Option<Option<String>>,
    verified: Option<bool>,
}

/// The user's subscriptions, in storage order; the stored name falls back
/// to the channel id.
pub(crate) async fn ltsync_list_subscriptions<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
) -> Result<Json<Vec<LtSubscription>>, LtError> {
    let (db, user) = authenticated(&state, &headers).await?;
    let rows = db
        .list_subscriptions(user.id, SERVICE)
        .await
        .map_err(|_| LtError::unavailable("subscription lookup failed"))?;
    let items = rows.iter().map(to_response).collect();
    Ok(Json(items))
}

/// Subscribe the user to a channel.
pub(crate) async fn ltsync_subscribe<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<(), LtError> {
    let (db, user) = authenticated(&state, &headers).await?;
    let parsed: ChannelIdBody =
        serde_json::from_slice(&body).map_err(|_| LtError::bad_request(INVALID_REQUEST))?;
    let channel_id = parsed
        .channel_id
        .filter(|id| !id.trim().is_empty())
        .ok_or_else(|| LtError::bad_request(INVALID_REQUEST))?;
    if !is_valid_channel_id(&channel_id) {
        return Err(LtError::bad_request(INVALID_REQUEST));
    }
    db.subscribe(user.id, SERVICE, &channel_id)
        .await
        .map_err(|_| LtError::unavailable("subscription storage failed"))?;
    Ok(())
}

/// Subscribe the user to a channel and store its name, avatar and verified
/// flag, updating them when the user is already subscribed.
pub(crate) async fn ltsync_upsert_subscription<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<LtChannel>, LtError> {
    let (db, user) = authenticated(&state, &headers).await?;
    let parsed: ChannelBody =
        serde_json::from_slice(&body).map_err(|_| LtError::bad_request(INVALID_REQUEST))?;
    let channel_id = parsed
        .id
        .filter(|id| !id.trim().is_empty())
        .ok_or_else(|| LtError::bad_request(INVALID_REQUEST))?;
    if !is_valid_channel_id(&channel_id) {
        return Err(LtError::bad_request(INVALID_REQUEST));
    }
    let name = parsed.name.unwrap_or_default();
    let avatar = parsed.avatar.unwrap_or(None);
    let verified = parsed.verified.unwrap_or(false);
    db.subscribe(user.id, SERVICE, &channel_id)
        .await
        .map_err(|_| LtError::unavailable("subscription storage failed"))?;
    db.set_subscription_meta(
        user.id,
        SERVICE,
        &channel_id,
        &name,
        avatar.as_deref(),
        verified,
    )
    .await
    .map_err(|_| LtError::unavailable("subscription storage failed"))?;
    let Some(row) = find_subscribed(db, user.id, &channel_id).await? else {
        return Err(LtError::unavailable("subscription storage failed"));
    };
    Ok(Json(to_channel(&row)))
}

/// The single subscription of the user; 404 when not subscribed.
pub(crate) async fn ltsync_get_subscription<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    Path(channel_id): Path<String>,
) -> Result<Json<LtSubscription>, LtError> {
    let (db, user) = authenticated(&state, &headers).await?;
    if !is_valid_channel_id(&channel_id) {
        return Err(LtError::bad_request(INVALID_REQUEST));
    }
    let Some(row) = find_subscribed(db, user.id, &channel_id).await? else {
        return Err(LtError::not_found(NOT_SUBSCRIBED));
    };
    Ok(Json(to_response(&row)))
}

/// Rename the subscription, keeping its stored avatar and verified flag.
pub(crate) async fn ltsync_rename_subscription<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    Path(channel_id): Path<String>,
    body: Bytes,
) -> Result<(), LtError> {
    let (db, user) = authenticated(&state, &headers).await?;
    if !is_valid_channel_id(&channel_id) {
        return Err(LtError::bad_request(INVALID_REQUEST));
    }
    let parsed: NameBody =
        serde_json::from_slice(&body).map_err(|_| LtError::bad_request(INVALID_REQUEST))?;
    let name = parsed
        .name
        .filter(|name| !name.trim().is_empty())
        .ok_or_else(|| LtError::bad_request(INVALID_REQUEST))?;
    let existing = find_subscribed(db, user.id, &channel_id).await?;
    let avatar = existing.as_ref().and_then(|row| row.avatar_url.clone());
    let verified = existing.is_some_and(|row| row.verified);
    db.subscribe(user.id, SERVICE, &channel_id)
        .await
        .map_err(|_| LtError::unavailable("subscription storage failed"))?;
    db.set_subscription_meta(
        user.id,
        SERVICE,
        &channel_id,
        &name,
        avatar.as_deref(),
        verified,
    )
    .await
    .map_err(|_| LtError::unavailable("subscription storage failed"))?;
    Ok(())
}

/// Unsubscribe the user from a channel; its group rows cascade.
pub(crate) async fn ltsync_unsubscribe<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    Path(channel_id): Path<String>,
) -> Result<(), LtError> {
    let (db, user) = authenticated(&state, &headers).await?;
    if !is_valid_channel_id(&channel_id) {
        return Err(LtError::bad_request(INVALID_REQUEST));
    }
    db.unsubscribe(user.id, SERVICE, &channel_id)
        .await
        .map_err(|_| LtError::unavailable("subscription storage failed"))?;
    Ok(())
}

/// The user's subscription row for the channel, if subscribed.
async fn find_subscribed(
    db: &db::Db,
    user_id: uuid::Uuid,
    channel_id: &str,
) -> Result<Option<db::Subscription>, LtError> {
    let rows = db
        .list_subscriptions(user_id, SERVICE)
        .await
        .map_err(|_| LtError::unavailable("subscription lookup failed"))?;
    Ok(rows.into_iter().find(|row| row.channel_id == channel_id))
}

/// The stored name of the row, falling back to the channel id.
fn stored_name(row: &db::Subscription) -> String {
    row.name.clone().unwrap_or_else(|| row.channel_id.clone())
}

/// The /v1 view of a stored subscription row.
fn to_response(row: &db::Subscription) -> LtSubscription {
    LtSubscription {
        id: row.channel_id.clone(),
        url: row.channel_id.clone(),
        name: stored_name(row),
        avatar: row.avatar_url.clone(),
        verified: row.verified,
    }
}

/// The Channel view of a stored subscription row, shared by the PUT
/// response and the group channel arrays.
pub(crate) fn to_channel(row: &db::Subscription) -> LtChannel {
    LtChannel {
        id: row.channel_id.clone(),
        name: stored_name(row),
        avatar: row.avatar_url.clone(),
        verified: row.verified,
    }
}
