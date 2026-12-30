//! The subscription-group queries: named groups of the user's channel
//! subscriptions, plus the membership rows that link a group to channels.

use std::collections::HashMap;

use uuid::Uuid;

use crate::Db;
use crate::DbError;

/// A subscription group with the ids of its member channels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubscriptionGroup {
    /// The group's id.
    pub id: Uuid,
    /// The group's title.
    pub title: String,
    /// The ids of the member channels, in no set order.
    pub channel_ids: Vec<String>,
}

impl Db {
    /// Create a group owned by the user with the given id and title.
    pub async fn create_group(&self, user_id: Uuid, id: Uuid, title: &str) -> Result<(), DbError> {
        sqlx::query("INSERT INTO subscription_groups (id, user_id, title) VALUES ($1, $2, $3)")
            .bind(id)
            .bind(user_id)
            .bind(title)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// The group owned by the user with the given id and its member channel
    /// ids; `None` when the group does not exist or belongs to someone else.
    pub async fn get_group(
        &self,
        user_id: Uuid,
        id: Uuid,
    ) -> Result<Option<SubscriptionGroup>, DbError> {
        let group = sqlx::query_as::<_, (Uuid, String)>(
            "SELECT id, title FROM subscription_groups WHERE id = $2 AND user_id = $1",
        )
        .bind(user_id)
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        let Some((id, title)) = group else {
            return Ok(None);
        };
        let channel_ids = self.group_channels(user_id, id).await?;
        Ok(Some(SubscriptionGroup {
            id,
            title,
            channel_ids,
        }))
    }

    /// All of the user's groups with their member channel ids, oldest first.
    pub async fn list_groups_with_channels(
        &self,
        user_id: Uuid,
    ) -> Result<Vec<SubscriptionGroup>, DbError> {
        let groups = sqlx::query_as::<_, (Uuid, String)>(
            "SELECT id, title FROM subscription_groups WHERE user_id = $1 \
                 ORDER BY created_at, id",
        )
        .bind(user_id)
        .fetch_all(&self.pool)
        .await?;
        // Every group's members in one query, not one query per group.
        let members = sqlx::query_as::<_, (Uuid, String)>(
            "SELECT channels.group_id, channels.channel_id \
             FROM subscription_group_channels AS channels \
             JOIN subscription_groups AS groups ON groups.id = channels.group_id \
             WHERE channels.user_id = $1 AND groups.user_id = $1",
        )
        .bind(user_id)
        .fetch_all(&self.pool)
        .await?;
        let mut by_group: HashMap<Uuid, Vec<String>> = HashMap::new();
        for (group_id, channel_id) in members {
            by_group.entry(group_id).or_default().push(channel_id);
        }
        let mut result = Vec::with_capacity(groups.len());
        for (id, title) in groups {
            let channel_ids = by_group.remove(&id).unwrap_or_default();
            result.push(SubscriptionGroup {
                id,
                title,
                channel_ids,
            });
        }
        Ok(result)
    }

    /// The member channel ids of the group owned by the user.
    pub async fn group_channels(
        &self,
        user_id: Uuid,
        group_id: Uuid,
    ) -> Result<Vec<String>, DbError> {
        let rows = sqlx::query_scalar::<_, String>(
            "SELECT channels.channel_id FROM subscription_group_channels AS channels \
             JOIN subscription_groups AS groups ON groups.id = channels.group_id \
             WHERE channels.user_id = $1 AND groups.user_id = $1 AND channels.group_id = $2",
        )
        .bind(user_id)
        .bind(group_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }

    /// Rename a group owned by the user.
    pub async fn rename_group(&self, user_id: Uuid, id: Uuid, title: &str) -> Result<(), DbError> {
        sqlx::query("UPDATE subscription_groups SET title = $3 WHERE id = $2 AND user_id = $1")
            .bind(user_id)
            .bind(id)
            .bind(title)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Delete a group owned by the user; its member rows are removed by cascade.
    pub async fn delete_group(&self, user_id: Uuid, id: Uuid) -> Result<(), DbError> {
        sqlx::query("DELETE FROM subscription_groups WHERE id = $2 AND user_id = $1")
            .bind(user_id)
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Link a channel to a group owned by the user; a second call is a no-op,
    /// and so is a group of another user (sec-accounts: the statement itself
    /// checks the owner, not only its callers).
    pub async fn add_group_channel(
        &self,
        user_id: Uuid,
        group_id: Uuid,
        service: &str,
        channel_id: &str,
    ) -> Result<(), DbError> {
        sqlx::query(
            "INSERT INTO subscription_group_channels (group_id, user_id, service, channel_id) \
             SELECT groups.id, groups.user_id, $3, $4 FROM subscription_groups AS groups \
             WHERE groups.id = $1 AND groups.user_id = $2 \
             ON CONFLICT (group_id, channel_id) DO NOTHING",
        )
        .bind(group_id)
        .bind(user_id)
        .bind(service)
        .bind(channel_id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Unlink a channel from a group owned by the user; a missing row is a no-op.
    pub async fn remove_group_channel(
        &self,
        user_id: Uuid,
        group_id: Uuid,
        service: &str,
        channel_id: &str,
    ) -> Result<(), DbError> {
        sqlx::query(
            "DELETE FROM subscription_group_channels \
             WHERE group_id = $1 AND user_id = $2 AND service = $3 AND channel_id = $4",
        )
        .bind(group_id)
        .bind(user_id)
        .bind(service)
        .bind(channel_id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "groups_tests.rs"]
mod tests;
