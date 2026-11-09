//! The /v1 subscription-group routes: create, list, single get, rename,
//! delete and the per-channel group links. The channels of a group are the
//! user's own subscription rows.

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::Json;
use serde::Deserialize;
use serde::Serialize;
use std::collections::HashMap;

use crate::config::ApiState;
use crate::ltsync::error::{LtError, authenticated};

const SERVICE: &str = "youtube";
const INVALID_TITLE: &str = "Title must be 1 to 100 characters.";
const GROUP_NOT_FOUND: &str = "Group not found.";
const NOT_SUBSCRIBED: &str = "Not subscribed.";

/// The `group` object inside the list and single responses.
#[derive(Serialize)]
pub(crate) struct GroupResponse {
    id: String,
    title: String,
}

/// One member channel of a group.
#[derive(Serialize, Clone)]
pub(crate) struct LtGroupChannel {
    id: String,
    name: String,
    avatar: Option<String>,
    verified: bool,
}

/// One entry of the GET list response.
#[derive(Serialize)]
pub(crate) struct GroupEntry {
    group: GroupResponse,
    channels: Vec<LtGroupChannel>,
}

/// The body of POST/PATCH group routes; the client id is ignored.
#[derive(Deserialize)]
struct GroupBody {
    #[allow(dead_code)]
    id: Option<String>,
    title: Option<String>,
}

/// Create a group with a fresh id and return it.
pub(crate) async fn ltsync_create_group<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<GroupResponse>, LtError> {
    let (db, user) = authenticated(&state, &headers).await?;
    let title = parse_title(&body)?;
    let id = uuid::Uuid::new_v4();
    db.create_group(user.id, id, &title)
        .await
        .map_err(|_| LtError::unavailable("group storage failed"))?;
    Ok(Json(GroupResponse {
        id: id.to_string(),
        title,
    }))
}

/// All of the user's groups with their member channels.
pub(crate) async fn ltsync_list_groups<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
) -> Result<Json<Vec<GroupEntry>>, LtError> {
    let (db, user) = authenticated(&state, &headers).await?;
    let (groups, channels) = group_channels(db, user.id).await?;
    let entries = groups
        .iter()
        .map(|group| GroupEntry {
            group: group_response(group.id, &group.title),
            channels: group
                .channel_ids
                .iter()
                .filter_map(|id| channels.get(id).cloned())
                .collect(),
        })
        .collect();
    Ok(Json(entries))
}

/// The single group of the user; 404 when missing or owned by someone else.
pub(crate) async fn ltsync_get_group<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    Path(gid): Path<String>,
) -> Result<Json<GroupEntry>, LtError> {
    let (db, user) = authenticated(&state, &headers).await?;
    let group = find_group(db, user.id, &gid).await?;
    let channels = subscription_channels(db, user.id).await?;
    let channels = group
        .channel_ids
        .iter()
        .filter_map(|id| channels.get(id).cloned())
        .collect();
    Ok(Json(GroupEntry {
        group: group_response(group.id, &group.title),
        channels,
    }))
}

/// Rename the group and return it.
pub(crate) async fn ltsync_rename_group<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    Path(gid): Path<String>,
    body: Bytes,
) -> Result<Json<GroupResponse>, LtError> {
    let (db, user) = authenticated(&state, &headers).await?;
    let title = parse_title(&body)?;
    let group = find_group(db, user.id, &gid).await?;
    db.rename_group(user.id, group.id, &title)
        .await
        .map_err(|_| LtError::unavailable("group storage failed"))?;
    Ok(Json(group_response(group.id, &title)))
}

/// Delete the group; its member rows cascade.
pub(crate) async fn ltsync_delete_group<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    Path(gid): Path<String>,
) -> Result<(), LtError> {
    let (db, user) = authenticated(&state, &headers).await?;
    let group = find_group(db, user.id, &gid).await?;
    db.delete_group(user.id, group.id)
        .await
        .map_err(|_| LtError::unavailable("group storage failed"))?;
    Ok(())
}

/// Add one of the user's subscriptions to the group; idempotent.
pub(crate) async fn ltsync_add_group_channel<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    Path((gid, channel_id)): Path<(String, String)>,
) -> Result<(), LtError> {
    let (db, user) = authenticated(&state, &headers).await?;
    let group = find_group(db, user.id, &gid).await?;
    if !subscribed(db, user.id, &channel_id).await? {
        return Err(LtError::not_found(NOT_SUBSCRIBED));
    }
    db.add_group_channel(user.id, group.id, SERVICE, &channel_id)
        .await
        .map_err(|_| LtError::unavailable("group storage failed"))?;
    Ok(())
}

/// Remove a channel from the group.
pub(crate) async fn ltsync_remove_group_channel<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    Path((gid, channel_id)): Path<(String, String)>,
) -> Result<(), LtError> {
    let (db, user) = authenticated(&state, &headers).await?;
    let group = find_group(db, user.id, &gid).await?;
    if !subscribed(db, user.id, &channel_id).await? {
        return Err(LtError::not_found(NOT_SUBSCRIBED));
    }
    db.remove_group_channel(user.id, group.id, SERVICE, &channel_id)
        .await
        .map_err(|_| LtError::unavailable("group storage failed"))?;
    Ok(())
}

/// The trimmed group title of a request body; 400 when it is not 1..=100
/// characters.
fn parse_title(body: &Bytes) -> Result<String, LtError> {
    let parsed: GroupBody =
        serde_json::from_slice(body).map_err(|_| LtError::bad_request("Invalid request sent."))?;
    valid_title(parsed.title.as_deref()).ok_or_else(|| LtError::bad_request(INVALID_TITLE))
}

/// The trimmed title when it is 1 to 100 characters.
fn valid_title(title: Option<&str>) -> Option<String> {
    let trimmed = title?.trim();
    (1..=100)
        .contains(&trimmed.chars().count())
        .then(|| trimmed.to_string())
}

/// The group owned by the user; an invalid uuid, a missing group or another
/// user's group is the 404.
async fn find_group(
    db: &db::Db,
    user_id: uuid::Uuid,
    gid: &str,
) -> Result<db::SubscriptionGroup, LtError> {
    let id = uuid::Uuid::parse_str(gid).map_err(|_| LtError::not_found(GROUP_NOT_FOUND))?;
    let Some(group) = db
        .get_group(user_id, id)
        .await
        .map_err(|_| LtError::unavailable("group lookup failed"))?
    else {
        return Err(LtError::not_found(GROUP_NOT_FOUND));
    };
    Ok(group)
}

/// Whether the user is subscribed to the channel.
async fn subscribed(db: &db::Db, user_id: uuid::Uuid, channel_id: &str) -> Result<bool, LtError> {
    let rows = db
        .list_subscriptions(user_id, SERVICE)
        .await
        .map_err(|_| LtError::unavailable("subscription lookup failed"))?;
    Ok(rows.iter().any(|row| row.channel_id == channel_id))
}

/// The user's subscription rows keyed by channel id.
async fn subscription_channels(
    db: &db::Db,
    user_id: uuid::Uuid,
) -> Result<HashMap<String, LtGroupChannel>, LtError> {
    let rows = db
        .list_subscriptions(user_id, SERVICE)
        .await
        .map_err(|_| LtError::unavailable("subscription lookup failed"))?;
    let mut channels = HashMap::with_capacity(rows.len());
    for row in &rows {
        channels.insert(
            row.channel_id.clone(),
            LtGroupChannel {
                id: row.channel_id.clone(),
                name: row.name.clone().unwrap_or_else(|| row.channel_id.clone()),
                avatar: row.avatar_url.clone(),
                verified: row.verified,
            },
        );
    }
    Ok(channels)
}

/// The user's groups and the channel map used to fill their entries.
async fn group_channels(
    db: &db::Db,
    user_id: uuid::Uuid,
) -> Result<(Vec<db::SubscriptionGroup>, HashMap<String, LtGroupChannel>), LtError> {
    let groups = db
        .list_groups_with_channels(user_id)
        .await
        .map_err(|_| LtError::unavailable("group lookup failed"))?;
    let channels = subscription_channels(db, user_id).await?;
    Ok((groups, channels))
}

/// The `group` object for an id and title.
fn group_response(id: uuid::Uuid, title: &str) -> GroupResponse {
    GroupResponse {
        id: id.to_string(),
        title: title.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_requires_one_to_one_hundred_characters() {
        assert_eq!(valid_title(Some("  Movies ")).as_deref(), Some("Movies"));
        assert_eq!(valid_title(Some("a")).as_deref(), Some("a"));
        assert!(valid_title(Some(&"a".repeat(100))).is_some());
        assert!(valid_title(None).is_none());
        assert!(valid_title(Some("")).is_none());
        assert!(valid_title(Some("   ")).is_none());
        assert!(valid_title(Some(&"a".repeat(101))).is_none());
        assert!(valid_title(Some(&"😀".repeat(101))).is_none());
        assert!(valid_title(Some(&"😀".repeat(100))).is_some());
    }
}
