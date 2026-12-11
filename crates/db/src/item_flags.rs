//! What rustpiped has learned about each video's playability (lib-1):
//! `members_only` and `age_restricted`, `None` while unknown.

use std::collections::HashMap;

use crate::Db;
use crate::DbError;

/// The known playability flags of one video.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ItemFlags {
    /// Only for channel members.
    pub members_only: Option<bool>,
    /// Age-restricted (unplayable through rustpiped).
    pub age_restricted: Option<bool>,
}

impl Db {
    /// Records what was learned about a video. A `None` keeps the stored
    /// value: only what this answer showed is written.
    pub async fn record_item_flags(
        &self,
        service: &str,
        video_id: &str,
        flags: ItemFlags,
    ) -> Result<(), DbError> {
        sqlx::query(
            "INSERT INTO item_flags (service, video_id, members_only, age_restricted, checked_at) \
             VALUES ($1, $2, $3, $4, now()) \
             ON CONFLICT (service, video_id) DO UPDATE SET \
             members_only = COALESCE(EXCLUDED.members_only, item_flags.members_only), \
             age_restricted = COALESCE(EXCLUDED.age_restricted, item_flags.age_restricted), \
             checked_at = now()",
        )
        .bind(service)
        .bind(video_id)
        .bind(flags.members_only)
        .bind(flags.age_restricted)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Marks videos members-only from a channel listing's badge (lib-2),
    /// only where nothing is known yet: a player answer is more direct
    /// evidence and is never overridden (a "members first" video keeps
    /// its badge for a while after it turns public).
    pub async fn mark_members_only_if_unknown(
        &self,
        service: &str,
        video_ids: &[String],
    ) -> Result<(), DbError> {
        if video_ids.is_empty() {
            return Ok(());
        }
        sqlx::query(
            "INSERT INTO item_flags (service, video_id, members_only, checked_at) \
             SELECT $1, video_id, true, now() FROM unnest($2::text[]) AS ids(video_id) \
             ON CONFLICT (service, video_id) DO UPDATE SET \
             members_only = true, checked_at = now() \
             WHERE item_flags.members_only IS NULL",
        )
        .bind(service)
        .bind(video_ids)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// YouTube feed videos discovered in the last `max_age_hours` that
    /// have no `item_flags` row yet and are already published (not
    /// upcoming), newest discovery first: the background check's queue.
    pub async fn unchecked_recent_videos(
        &self,
        max_age_hours: i32,
        limit: i64,
    ) -> Result<Vec<String>, DbError> {
        let rows: Vec<(String,)> = sqlx::query_as(
            "SELECT f.video_id FROM feed_items f \
             LEFT JOIN item_flags i ON i.service = 'youtube' AND i.video_id = f.video_id \
             WHERE f.service = 'youtube' AND i.video_id IS NULL \
             AND f.discovered_at > now() - make_interval(hours => $1) \
             AND f.uploaded_ms <= (extract(epoch FROM now()) * 1000)::bigint \
             GROUP BY f.video_id ORDER BY max(f.discovered_at) DESC LIMIT $2",
        )
        .bind(max_age_hours)
        .bind(limit)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(|(id,)| id).collect())
    }

    /// The stored flags for `video_ids` of `service`; videos with nothing
    /// stored are absent from the map.
    pub async fn item_flags(
        &self,
        service: &str,
        video_ids: &[String],
    ) -> Result<HashMap<String, ItemFlags>, DbError> {
        if video_ids.is_empty() {
            return Ok(HashMap::new());
        }
        let rows: Vec<(String, Option<bool>, Option<bool>)> = sqlx::query_as(
            "SELECT video_id, members_only, age_restricted FROM item_flags \
             WHERE service = $1 AND video_id = ANY($2)",
        )
        .bind(service)
        .bind(video_ids)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|(video_id, members_only, age_restricted)| {
                (
                    video_id,
                    ItemFlags {
                        members_only,
                        age_restricted,
                    },
                )
            })
            .collect())
    }
}

#[cfg(test)]
#[path = "item_flags_tests.rs"]
mod tests;
