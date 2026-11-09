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

/// One entry of the GET /v1/subscriptions response.
#[derive(Serialize)]
pub(crate) struct LtSubscription {
    url: String,
    name: String,
    avatar: Option<String>,
    verified: bool,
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

/// Rename the subscription (setting its name) and keep it subscribed.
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
    db.subscribe(user.id, SERVICE, &channel_id)
        .await
        .map_err(|_| LtError::unavailable("subscription storage failed"))?;
    db.set_subscription_meta(user.id, SERVICE, &channel_id, &name, None, false)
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

/// The /v1 view of a stored subscription row.
fn to_response(row: &db::Subscription) -> LtSubscription {
    LtSubscription {
        url: row.channel_id.clone(),
        name: row.name.clone().unwrap_or_else(|| row.channel_id.clone()),
        avatar: row.avatar_url.clone(),
        verified: row.verified,
    }
}
