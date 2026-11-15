//! The web player's watch-history core: the record the `POST /ui/history`
//! form post writes, reusing the same database row as `POST /x/history` but
//! without the extractor snapshot.

use crate::api_error::ApiError;

/// Record a watch from the web player form: a silent no-op when the user has
/// history disabled (returns `false` without writing), otherwise one row per
/// video with a latest-wins position and the supplied title. Returns `true`
/// when a row was written, `false` when the write was skipped.
pub async fn record_web_watch(
    db: &db::Db,
    user: &db::User,
    video_id: &str,
    position: i64,
    duration: Option<i64>,
    title: Option<&str>,
) -> Result<bool, ApiError> {
    if !user.history_enabled {
        return Ok(false);
    }
    db.record_watch(
        user.id, video_id, position, duration, title, None, None, None,
    )
    .await
    .map_err(|_| ApiError::unavailable("history storage failed").user_facing())?;
    Ok(true)
}
