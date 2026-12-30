//! The database-backed helpers of the web feed page: the watched-video set
//! for the "hide watched" filter and the last-feed-visit timestamp for the
//! "new since last visit" filter.

use std::collections::HashSet;

use time::OffsetDateTime;

use crate::api_error::ApiError;

/// Which of `video_ids` the user has watched, for the "hide watched" feed
/// filter.
pub async fn watched_video_ids(
    db: &db::Db,
    user: &db::User,
    video_ids: &[String],
) -> Result<HashSet<String>, ApiError> {
    db.watched_video_ids(user.id, video_ids)
        .await
        .map_err(|_| ApiError::unavailable("watch history lookup failed").user_facing())
}

/// The moment the user last opened the web feed page, if ever.
pub async fn feed_seen_at(
    db: &db::Db,
    user: &db::User,
) -> Result<Option<OffsetDateTime>, ApiError> {
    db.feed_seen_at(user.id)
        .await
        .map_err(|_| ApiError::unavailable("feed visit lookup failed").user_facing())
}

/// Record that the user opened the web feed page now.
pub async fn touch_feed_seen(db: &db::Db, user: &db::User) -> Result<(), ApiError> {
    db.touch_feed_seen(user.id)
        .await
        .map_err(|_| ApiError::unavailable("feed visit update failed").user_facing())
}
