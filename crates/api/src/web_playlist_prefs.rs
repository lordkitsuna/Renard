use crate::ApiError;

pub async fn playlist_remember(
    db: &db::Db,
    user: &db::User,
    playlist_id: &str,
) -> Result<bool, ApiError> {
    db.get_playlist_pref(user.id, playlist_id)
        .await
        .map(|remember| remember.unwrap_or(true))
        .map_err(|_| ApiError::unavailable("playlist prefs lookup failed").user_facing())
}

pub async fn set_playlist_remember(
    db: &db::Db,
    user: &db::User,
    playlist_id: &str,
    remember: bool,
) -> Result<(), ApiError> {
    db.set_playlist_pref(user.id, playlist_id, remember)
        .await
        .map_err(|_| ApiError::unavailable("playlist prefs update failed").user_facing())
}
