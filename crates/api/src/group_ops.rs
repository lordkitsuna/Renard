//! Subscription groups as plain operations for the web UI (2026-12-06):
//! list, create, rename, delete, and set a group's channels. Same storage
//! and title rule (1 to 100 characters) as the LibreTube `/v1` group
//! routes; a group's channels are always the user's own YouTube
//! subscriptions.

use std::collections::HashSet;

use uuid::Uuid;

use crate::config::ApiState;

/// The most groups one user may have.
pub const MAX_GROUPS_PER_USER: usize = 100;
/// The service subscription groups are kept for.
const SERVICE: &str = "youtube";

/// One subscription group of a user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupView {
    /// The group's id.
    pub id: Uuid,
    /// Its title.
    pub title: String,
    /// The channel ids of its members.
    pub channel_ids: Vec<String>,
}

/// Why a group operation did not happen. [`GroupOpError::message`] is safe
/// to show the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupOpError {
    /// No account database on this instance.
    Disabled,
    /// The title is empty or longer than 100 characters.
    BadTitle,
    /// No such group of this user.
    NotFound,
    /// The user already has [`MAX_GROUPS_PER_USER`] groups.
    TooMany,
    /// The database failed.
    Storage,
}

impl GroupOpError {
    /// The user-facing explanation.
    #[must_use]
    pub fn message(self) -> &'static str {
        match self {
            Self::Disabled => "Groups are not available on this instance.",
            Self::BadTitle => "Give the group a name (up to 100 characters).",
            Self::NotFound => "That group is no longer there.",
            Self::TooMany => "You have reached the limit of 100 groups.",
            Self::Storage => "Groups are temporarily unavailable. Please try again in a minute.",
        }
    }
}

fn database<E>(state: &ApiState<E>) -> Result<&db::Db, GroupOpError> {
    state.db.as_ref().ok_or(GroupOpError::Disabled)
}

fn view(group: db::SubscriptionGroup) -> GroupView {
    GroupView {
        id: group.id,
        title: group.title,
        channel_ids: group.channel_ids,
    }
}

/// The user's groups, oldest first.
///
/// # Errors
/// `Disabled` / `Storage`.
pub async fn user_groups<E>(
    state: &ApiState<E>,
    user: Uuid,
) -> Result<Vec<GroupView>, GroupOpError> {
    let groups = database(state)?
        .list_groups_with_channels(user)
        .await
        .map_err(|_| GroupOpError::Storage)?;
    Ok(groups.into_iter().map(view).collect())
}

/// One group of the user.
///
/// # Errors
/// `NotFound`, `Disabled`, `Storage`.
pub async fn user_group<E>(
    state: &ApiState<E>,
    user: Uuid,
    group: Uuid,
) -> Result<GroupView, GroupOpError> {
    database(state)?
        .get_group(user, group)
        .await
        .map_err(|_| GroupOpError::Storage)?
        .map(view)
        .ok_or(GroupOpError::NotFound)
}

/// Creates an empty group named `title` (trimmed).
///
/// # Errors
/// `BadTitle`, `TooMany`, `Disabled`, `Storage`.
pub async fn create_user_group<E>(
    state: &ApiState<E>,
    user: Uuid,
    title: &str,
) -> Result<Uuid, GroupOpError> {
    let title = crate::ltsync::groups::valid_title(Some(title)).ok_or(GroupOpError::BadTitle)?;
    if user_groups(state, user).await?.len() >= MAX_GROUPS_PER_USER {
        return Err(GroupOpError::TooMany);
    }
    let id = Uuid::new_v4();
    database(state)?
        .create_group(user, id, &title)
        .await
        .map_err(|_| GroupOpError::Storage)?;
    Ok(id)
}

/// Renames the user's group.
///
/// # Errors
/// `BadTitle`, `NotFound`, `Disabled`, `Storage`.
pub async fn rename_user_group<E>(
    state: &ApiState<E>,
    user: Uuid,
    group: Uuid,
    title: &str,
) -> Result<(), GroupOpError> {
    let title = crate::ltsync::groups::valid_title(Some(title)).ok_or(GroupOpError::BadTitle)?;
    user_group(state, user, group).await?;
    database(state)?
        .rename_group(user, group, &title)
        .await
        .map_err(|_| GroupOpError::Storage)
}

/// Deletes the user's group (its memberships go with it).
///
/// # Errors
/// `NotFound`, `Disabled`, `Storage`.
pub async fn delete_user_group<E>(
    state: &ApiState<E>,
    user: Uuid,
    group: Uuid,
) -> Result<(), GroupOpError> {
    user_group(state, user, group).await?;
    database(state)?
        .delete_group(user, group)
        .await
        .map_err(|_| GroupOpError::Storage)
}

/// Makes `wanted` the group's channels: ids the user is not subscribed to
/// (on YouTube) are ignored; channels no longer wanted are removed.
///
/// # Errors
/// `NotFound`, `Disabled`, `Storage`.
pub async fn set_user_group_channels<E>(
    state: &ApiState<E>,
    user: Uuid,
    group: Uuid,
    wanted: &[String],
) -> Result<(), GroupOpError> {
    let current = user_group(state, user, group).await?;
    let db = database(state)?;
    let subscribed: HashSet<String> = db
        .list_subscriptions(user, SERVICE)
        .await
        .map_err(|_| GroupOpError::Storage)?
        .into_iter()
        .map(|subscription| subscription.channel_id)
        .collect();
    let wanted: HashSet<&str> = wanted
        .iter()
        .map(String::as_str)
        .filter(|id| subscribed.contains(*id))
        .collect();
    let have: HashSet<&str> = current.channel_ids.iter().map(String::as_str).collect();
    for channel in wanted.difference(&have) {
        db.add_group_channel(user, group, SERVICE, channel)
            .await
            .map_err(|_| GroupOpError::Storage)?;
    }
    for channel in have.difference(&wanted) {
        db.remove_group_channel(user, group, SERVICE, channel)
            .await
            .map_err(|_| GroupOpError::Storage)?;
    }
    Ok(())
}
