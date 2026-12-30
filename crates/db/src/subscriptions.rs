use uuid::Uuid;

use crate::Db;
use crate::DbError;

/// A channel subscription row: the channel id plus a lazily filled metadata
/// snapshot (`name`, `avatar_url`, `verified`).
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Subscription {
    pub channel_id: String,
    pub name: Option<String>,
    pub avatar_url: Option<String>,
    pub verified: bool,
    /// The Twitch login of a follow; `None` for YouTube subscriptions.
    pub handle: Option<String>,
}

impl Db {
    /// Subscribe the user to a channel; a second call is a no-op.
    pub async fn subscribe(
        &self,
        user_id: Uuid,
        service: &str,
        channel_id: &str,
    ) -> Result<(), DbError> {
        sqlx::query(
            "INSERT INTO subscriptions (user_id, service, channel_id) \
             VALUES ($1, $2, $3) \
             ON CONFLICT (user_id, service, channel_id) DO NOTHING",
        )
        .bind(user_id)
        .bind(service)
        .bind(channel_id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Creates the account's follow of a Twitch channel without looking
    /// anything up: `channel_id` is the numeric user id, `name` the display
    /// name (fallback: the login) and `handle` the login, so the UI can link
    /// to the channel. A second call for the same channel is a no-op.
    pub async fn subscribe_twitch(
        &self,
        user_id: uuid::Uuid,
        channel_id: &str,
        name: &str,
        handle: &str,
    ) -> Result<bool, DbError> {
        let result = sqlx::query(
            "INSERT INTO subscriptions (user_id, service, channel_id, name, handle) \
             VALUES ($1, 'twitch', $2, $3, $4) \
             ON CONFLICT (user_id, service, channel_id) DO NOTHING",
        )
        .bind(user_id)
        .bind(channel_id)
        .bind(name)
        .bind(handle)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() > 0)
    }

    /// Unsubscribe the user from a channel; `true` when a row was removed.
    pub async fn unsubscribe(
        &self,
        user_id: Uuid,
        service: &str,
        channel_id: &str,
    ) -> Result<bool, DbError> {
        let result = sqlx::query(
            "DELETE FROM subscriptions WHERE user_id = $1 AND service = $2 AND channel_id = $3",
        )
        .bind(user_id)
        .bind(service)
        .bind(channel_id)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() > 0)
    }

    /// Whether the user is subscribed to the channel.
    pub async fn is_subscribed(
        &self,
        user_id: Uuid,
        service: &str,
        channel_id: &str,
    ) -> Result<bool, DbError> {
        let row: (bool,) = sqlx::query_as(
            "SELECT EXISTS (SELECT 1 FROM subscriptions WHERE user_id = $1 AND service = $2 AND channel_id = $3)",
        )
        .bind(user_id)
        .bind(service)
        .bind(channel_id)
        .fetch_one(&self.pool)
        .await?;
        Ok(row.0)
    }

    /// The user's subscription to one channel, if subscribed.
    pub async fn subscription(
        &self,
        user_id: Uuid,
        service: &str,
        channel_id: &str,
    ) -> Result<Option<Subscription>, DbError> {
        let row = sqlx::query_as::<_, Subscription>(
            "SELECT channel_id, name, avatar_url, verified, handle FROM subscriptions \
             WHERE user_id = $1 AND service = $2 AND channel_id = $3",
        )
        .bind(user_id)
        .bind(service)
        .bind(channel_id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row)
    }

    /// The user's subscriptions, in storage order.
    pub async fn list_subscriptions(
        &self,
        user_id: Uuid,
        service: &str,
    ) -> Result<Vec<Subscription>, DbError> {
        let rows = sqlx::query_as::<_, Subscription>(
            "SELECT channel_id, name, avatar_url, verified, handle FROM subscriptions \
             WHERE user_id = $1 AND service = $2",
        )
        .bind(user_id)
        .bind(service)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }

    /// Store a batch of channel ids for the user, one transaction; with
    /// `replace` the user's subscriptions that are not in the batch are
    /// deleted first. Rows the batch keeps stay as they are: deleting and
    /// re-inserting them would cascade into (and silently empty) the
    /// user's subscription groups and drop the stored name and avatar.
    /// Returns the number of rows inserted; with `replace`, the number of
    /// the batch's channels the user is now subscribed to (kept or new),
    /// as when every row was re-inserted.
    pub async fn import_subscriptions(
        &self,
        user_id: Uuid,
        service: &str,
        channel_ids: &[String],
        replace: bool,
    ) -> Result<u64, DbError> {
        let mut transaction = self.pool.begin().await?;
        let mut kept = 0u64;
        if replace {
            sqlx::query(
                "DELETE FROM subscriptions \
                 WHERE user_id = $1 AND service = $2 AND channel_id <> ALL($3::text[])",
            )
            .bind(user_id)
            .bind(service)
            .bind(channel_ids)
            .execute(&mut *transaction)
            .await?;
            let count: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM subscriptions \
                 WHERE user_id = $1 AND service = $2 AND channel_id = ANY($3::text[])",
            )
            .bind(user_id)
            .bind(service)
            .bind(channel_ids)
            .fetch_one(&mut *transaction)
            .await?;
            kept = u64::try_from(count).unwrap_or(0);
        }
        let inserted = if channel_ids.is_empty() {
            0
        } else {
            sqlx::query(
                "INSERT INTO subscriptions (user_id, service, channel_id) \
                 SELECT $1, $2, unnest($3::text[]) \
                 ON CONFLICT (user_id, service, channel_id) DO NOTHING",
            )
            .bind(user_id)
            .bind(service)
            .bind(channel_ids)
            .execute(&mut *transaction)
            .await?
            .rows_affected()
        };
        transaction.commit().await?;
        Ok(kept + inserted)
    }

    /// Store the metadata snapshot of one subscription row.
    pub async fn set_subscription_meta(
        &self,
        user_id: Uuid,
        service: &str,
        channel_id: &str,
        name: &str,
        avatar_url: Option<&str>,
        verified: bool,
    ) -> Result<(), DbError> {
        sqlx::query(
            "UPDATE subscriptions SET name = $4, avatar_url = $5, verified = $6 \
             WHERE user_id = $1 AND service = $2 AND channel_id = $3",
        )
        .bind(user_id)
        .bind(service)
        .bind(channel_id)
        .bind(name)
        .bind(avatar_url)
        .bind(verified)
        .execute(&self.pool)
        .await?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "subscriptions_tests.rs"]
mod tests;
