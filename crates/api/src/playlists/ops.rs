//! A signed-in user's own playlists as plain operations (web UI, 2026-12-06),
//! with the same rules as the Piped `/user/playlists/*` routes: name and
//! description limits, the per-playlist video cap, and video snapshots
//! taken through the extractor.

use extractor::Extractor;
use model::video_id::VideoId;
use uuid::Uuid;

use super::base::{MAX_PLAYLIST_VIDEOS, PLAYLIST_LIMIT, playlist_description, playlist_name};
use super::snapshots::snapshot_videos;
use crate::config::ApiState;

/// Why a playlist operation did not happen. [`PlaylistOpError::message`]
/// is safe to show the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaylistOpError {
    /// No account database on this instance.
    Disabled,
    /// The name is empty or longer than 100 characters.
    BadName,
    /// The description is longer than 1000 characters.
    BadDescription,
    /// The video id is not valid.
    BadVideo,
    /// No such playlist of this user (or the video moved meanwhile).
    NotFound,
    /// The playlist already holds the maximum number of videos.
    Full,
    /// The user already has [`db::MAX_USER_PLAYLISTS`] playlists.
    TooMany,
    /// The database failed.
    Storage,
}

impl PlaylistOpError {
    /// The user-facing explanation.
    #[must_use]
    pub fn message(self) -> &'static str {
        match self {
            Self::Disabled => "Playlists are not available on this instance.",
            Self::BadName => "Give the playlist a name (up to 100 characters).",
            Self::BadDescription => "The description can be at most 1000 characters.",
            Self::BadVideo => "That video id is not valid.",
            Self::NotFound => "That playlist (or video) is no longer there.",
            Self::Full => "That playlist is full (5000 videos).",
            Self::TooMany => PLAYLIST_LIMIT,
            Self::Storage => "Playlists are temporarily unavailable. Please try again in a minute.",
        }
    }
}

fn database<E>(state: &ApiState<E>) -> Result<&db::Db, PlaylistOpError> {
    state.db.as_ref().ok_or(PlaylistOpError::Disabled)
}

async fn owned(db: &db::Db, user: Uuid, playlist: Uuid) -> Result<(), PlaylistOpError> {
    match db.playlist_exists_for_user(user, playlist).await {
        Ok(true) => Ok(()),
        Ok(false) => Err(PlaylistOpError::NotFound),
        Err(_) => Err(PlaylistOpError::Storage),
    }
}

/// The user's playlists, oldest first.
///
/// # Errors
/// `Disabled` / `Storage`.
pub async fn user_playlist_list<E>(
    state: &ApiState<E>,
    user: Uuid,
) -> Result<Vec<db::Playlist>, PlaylistOpError> {
    database(state)?
        .list_playlists(user)
        .await
        .map_err(|_| PlaylistOpError::Storage)
}

/// Creates an empty playlist named `name` (trimmed).
///
/// # Errors
/// `BadName`, `TooMany`, `Disabled`, `Storage`.
pub async fn user_playlist_create<E>(
    state: &ApiState<E>,
    user: Uuid,
    name: &str,
) -> Result<Uuid, PlaylistOpError> {
    let name = playlist_name(&Some(name.to_owned())).ok_or(PlaylistOpError::BadName)?;
    database(state)?
        .create_playlist(user, &name)
        .await
        .map_err(|error| match error {
            db::DbError::LimitReached(_) => PlaylistOpError::TooMany,
            _ => PlaylistOpError::Storage,
        })
}

/// Renames the user's playlist and sets its description.
///
/// # Errors
/// `BadName`, `BadDescription`, `NotFound`, `Disabled`, `Storage`.
pub async fn user_playlist_edit<E>(
    state: &ApiState<E>,
    user: Uuid,
    playlist: Uuid,
    name: &str,
    description: &str,
) -> Result<(), PlaylistOpError> {
    let name = playlist_name(&Some(name.to_owned())).ok_or(PlaylistOpError::BadName)?;
    let description = playlist_description(&Some(description.to_owned()))
        .ok_or(PlaylistOpError::BadDescription)?;
    let db = database(state)?;
    owned(db, user, playlist).await?;
    db.rename_playlist(user, playlist, &name)
        .await
        .map_err(|_| PlaylistOpError::Storage)?;
    db.set_playlist_description(user, playlist, &description)
        .await
        .map_err(|_| PlaylistOpError::Storage)
}

/// Deletes the user's playlist.
///
/// # Errors
/// `NotFound`, `Disabled`, `Storage`.
pub async fn user_playlist_delete<E>(
    state: &ApiState<E>,
    user: Uuid,
    playlist: Uuid,
) -> Result<(), PlaylistOpError> {
    let db = database(state)?;
    owned(db, user, playlist).await?;
    db.delete_playlist(user, playlist)
        .await
        .map_err(|_| PlaylistOpError::Storage)
}

/// Appends `video` to the user's playlist (its title, uploader and
/// thumbnail snapshotted through the extractor, like the Piped route).
///
/// # Errors
/// `BadVideo`, `Full`, `NotFound`, `Disabled`, `Storage`.
pub async fn user_playlist_add_video<E>(
    state: &ApiState<E>,
    user: Uuid,
    playlist: Uuid,
    video: &str,
) -> Result<(), PlaylistOpError>
where
    E: Extractor + Send + Sync + 'static,
{
    let video = VideoId::try_new(video).map_err(|_| PlaylistOpError::BadVideo)?;
    let db = database(state)?;
    owned(db, user, playlist).await?;
    let count = db
        .playlist_video_count(playlist)
        .await
        .map_err(|_| PlaylistOpError::Storage)?;
    if count >= MAX_PLAYLIST_VIDEOS {
        return Err(PlaylistOpError::Full);
    }
    let snapshots = snapshot_videos(&state.extractor, &[video]).await;
    db.add_playlist_videos(playlist, &snapshots)
        .await
        .map(|_| ())
        .map_err(|_| PlaylistOpError::Storage)
}

/// Removes the video at `position`, but only while that position still
/// holds `video` (a page shown before another removal must not remove a
/// different video).
///
/// # Errors
/// `NotFound` (moved or gone), `Disabled`, `Storage`.
pub async fn user_playlist_remove_video<E>(
    state: &ApiState<E>,
    user: Uuid,
    playlist: Uuid,
    position: i64,
    video: &str,
) -> Result<(), PlaylistOpError> {
    let db = database(state)?;
    owned(db, user, playlist).await?;
    let videos = db
        .list_playlist_videos(playlist)
        .await
        .map_err(|_| PlaylistOpError::Storage)?;
    if !videos
        .iter()
        .any(|entry| entry.position == position && entry.video_id == video)
    {
        return Err(PlaylistOpError::NotFound);
    }
    match db.remove_playlist_video_at(playlist, position).await {
        Ok(true) => Ok(()),
        Ok(false) => Err(PlaylistOpError::NotFound),
        Err(_) => Err(PlaylistOpError::Storage),
    }
}

/// A playlist as anyone with its link sees it (Piped user playlists are
/// public by link): the header and its videos; `None` when there is none.
///
/// # Errors
/// `Disabled` / `Storage`.
pub async fn public_user_playlist<E>(
    state: &ApiState<E>,
    playlist: Uuid,
) -> Result<Option<(db::PublicPlaylist, Vec<db::PlaylistVideo>)>, PlaylistOpError> {
    let db = database(state)?;
    let Some(header) = db
        .get_public_playlist(playlist)
        .await
        .map_err(|_| PlaylistOpError::Storage)?
    else {
        return Ok(None);
    };
    let videos = db
        .list_playlist_videos(playlist)
        .await
        .map_err(|_| PlaylistOpError::Storage)?;
    Ok(Some((header, videos)))
}

/// Whether `user` owns `playlist`.
///
/// # Errors
/// `Disabled` / `Storage`.
pub async fn user_owns_playlist<E>(
    state: &ApiState<E>,
    user: Uuid,
    playlist: Uuid,
) -> Result<bool, PlaylistOpError> {
    database(state)?
        .playlist_exists_for_user(user, playlist)
        .await
        .map_err(|_| PlaylistOpError::Storage)
}
