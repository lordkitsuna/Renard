//! Per-user web UI preferences (prefs-1): one JSON object per user. The
//! shape belongs to the api crate (`UiPrefs`); this module only stores and
//! loads the object.

use serde_json::Value;
use uuid::Uuid;

use crate::Db;
use crate::DbError;

impl Db {
    /// The user's stored preferences object, or `None` when none was saved.
    pub async fn user_preferences(&self, user_id: Uuid) -> Result<Option<Value>, DbError> {
        let row: Option<(Value,)> =
            sqlx::query_as("SELECT prefs FROM user_preferences WHERE user_id = $1")
                .bind(user_id)
                .fetch_optional(&self.pool)
                .await?;
        Ok(row.map(|(prefs,)| prefs))
    }

    /// Stores (or replaces) the user's preferences object.
    pub async fn set_user_preferences(&self, user_id: Uuid, prefs: &Value) -> Result<(), DbError> {
        sqlx::query(
            "INSERT INTO user_preferences (user_id, prefs, updated_at) VALUES ($1, $2, now()) \
             ON CONFLICT (user_id) DO UPDATE SET prefs = EXCLUDED.prefs, updated_at = now()",
        )
        .bind(user_id)
        .bind(prefs)
        .execute(&self.pool)
        .await?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "user_preferences_tests.rs"]
mod tests;
