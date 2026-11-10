//! The /v1/playlist_bookmarks routes: list, get, upsert and delete the
//! user's saved external playlists.

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::http::StatusCode;
use axum::response::Json;
use serde::Deserialize;
use serde::Serialize;

use crate::config::ApiState;
use crate::ltsync::error::{LtError, authenticated};
use crate::ltsync::playlists::LtChannel;
use crate::playlists::{playlist_description, playlist_name};

const INVALID_REQUEST: &str = "Invalid request sent.";
const BOOKMARK_NOT_FOUND: &str = "Bookmark not found.";
const MAX_URL_LENGTH: usize = 2048;
const MAX_UPLOADER_NAME_LENGTH: usize = 200;
const MAX_PLAYLIST_ID_LENGTH: usize = 128;

/// The playlist part of one v1 playlist bookmark.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub(crate) struct LtBookmarkPlaylist {
    id: String,
    title: String,
    #[serde(default)]
    description: String,
    thumbnail_url: Option<String>,
    video_count: Option<i64>,
}

/// One v1 playlist bookmark: the playlist and its uploader channel.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub(crate) struct LtBookmark {
    playlist: LtBookmarkPlaylist,
    uploader: LtChannel,
}

/// Whether `id` is a plausible public YouTube playlist id: 1 to 128
/// characters, each a letter, a digit, `_` or `-`.
pub(crate) fn valid_public_playlist_id(id: &str) -> bool {
    !id.is_empty()
        && id.chars().count() <= MAX_PLAYLIST_ID_LENGTH
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// Checks one incoming bookmark; 400 when the id, the title, a length
/// limit or the video count is violated.
fn valid_bookmark(bookmark: &LtBookmark) -> Result<(), LtError> {
    let playlist = &bookmark.playlist;
    if !valid_public_playlist_id(&playlist.id) {
        return Err(LtError::bad_request(INVALID_REQUEST));
    }
    if playlist_name(&Some(playlist.title.trim().to_owned())).is_none() {
        return Err(LtError::bad_request(INVALID_REQUEST));
    }
    if playlist_description(&Some(playlist.description.clone())).is_none() {
        return Err(LtError::bad_request(INVALID_REQUEST));
    }
    let overlong_url =
        |url: Option<&str>| url.is_some_and(|url| url.chars().count() > MAX_URL_LENGTH);
    if overlong_url(playlist.thumbnail_url.as_deref())
        || overlong_url(bookmark.uploader.avatar.as_deref())
    {
        return Err(LtError::bad_request(INVALID_REQUEST));
    }
    if bookmark.uploader.name.chars().count() > MAX_UPLOADER_NAME_LENGTH {
        return Err(LtError::bad_request(INVALID_REQUEST));
    }
    if playlist.video_count.is_some_and(|count| count < 0) {
        return Err(LtError::bad_request(INVALID_REQUEST));
    }
    Ok(())
}

/// The stored form of an incoming v1 bookmark; the title and description
/// are trimmed.
fn bookmark_to_db(bookmark: &LtBookmark) -> db::Bookmark {
    db::Bookmark {
        playlist_id: bookmark.playlist.id.clone(),
        title: bookmark.playlist.title.trim().to_owned(),
        description: bookmark.playlist.description.trim().to_owned(),
        thumbnail_url: bookmark.playlist.thumbnail_url.clone(),
        video_count: bookmark.playlist.video_count,
        uploader_channel_id: Some(bookmark.uploader.id.clone()),
        uploader_name: bookmark.uploader.name.clone(),
        uploader_avatar: bookmark.uploader.avatar.clone(),
        uploader_verified: bookmark.uploader.verified,
    }
}

/// The v1 form of a stored bookmark; a missing channel id falls back to
/// the empty string and the unknown fields stay null.
fn bookmark_to_lt(bookmark: &db::Bookmark) -> LtBookmark {
    LtBookmark {
        playlist: LtBookmarkPlaylist {
            id: bookmark.playlist_id.clone(),
            title: bookmark.title.clone(),
            description: bookmark.description.clone(),
            thumbnail_url: bookmark.thumbnail_url.clone(),
            video_count: bookmark.video_count,
        },
        uploader: LtChannel {
            id: bookmark.uploader_channel_id.clone().unwrap_or_default(),
            name: bookmark.uploader_name.clone(),
            avatar: bookmark.uploader_avatar.clone(),
            verified: bookmark.uploader_verified,
        },
    }
}

/// The user's bookmarks, newest added first.
pub(crate) async fn ltsync_list_playlist_bookmarks<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
) -> Result<Json<Vec<LtBookmark>>, LtError> {
    let (db, user) = authenticated(&state, &headers).await?;
    let rows = db
        .list_bookmarks(user.id)
        .await
        .map_err(|_| LtError::unavailable("bookmark lookup failed"))?;
    Ok(Json(rows.iter().map(bookmark_to_lt).collect()))
}

/// One bookmark by its public playlist id; 404 when the user has no such
/// bookmark or the id is not a playlist id at all.
pub(crate) async fn ltsync_get_playlist_bookmark<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    Path(public_playlist_id): Path<String>,
) -> Result<Json<LtBookmark>, LtError> {
    let (db, user) = authenticated(&state, &headers).await?;
    if !valid_public_playlist_id(&public_playlist_id) {
        return Err(LtError::not_found(BOOKMARK_NOT_FOUND));
    }
    let Some(bookmark) = db
        .get_bookmark(user.id, &public_playlist_id)
        .await
        .map_err(|_| LtError::unavailable("bookmark lookup failed"))?
    else {
        return Err(LtError::not_found(BOOKMARK_NOT_FOUND));
    };
    Ok(Json(bookmark_to_lt(&bookmark)))
}

/// Upserts one bookmark by its playlist id and echoes it.
pub(crate) async fn ltsync_upsert_playlist_bookmark<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<LtBookmark>, LtError> {
    let (db, user) = authenticated(&state, &headers).await?;
    let parsed: LtBookmark =
        serde_json::from_slice(&body).map_err(|_| LtError::bad_request(INVALID_REQUEST))?;
    valid_bookmark(&parsed)?;
    db.upsert_bookmark(user.id, &bookmark_to_db(&parsed))
        .await
        .map_err(|_| LtError::unavailable("bookmark storage failed"))?;
    Ok(Json(parsed))
}

/// Removes one bookmark by its public playlist id; an absent bookmark
/// still answers 200.
pub(crate) async fn ltsync_delete_playlist_bookmark<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    Path(public_playlist_id): Path<String>,
) -> Result<StatusCode, LtError> {
    let (db, user) = authenticated(&state, &headers).await?;
    if !valid_public_playlist_id(&public_playlist_id) {
        return Err(LtError::not_found(BOOKMARK_NOT_FOUND));
    }
    db.delete_bookmark(user.id, &public_playlist_id)
        .await
        .map_err(|_| LtError::unavailable("bookmark storage failed"))?;
    Ok(StatusCode::OK)
}

#[cfg(test)]
#[path = "bookmarks_tests.rs"]
mod tests;
