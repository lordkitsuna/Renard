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
