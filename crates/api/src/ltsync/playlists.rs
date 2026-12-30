//! The /v1 playlist routes: list, create, single get/update/delete and the
//! videos append/remove. They share the playlist rows of the Piped
//! /user/playlists routes.

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::Json;
use serde::Deserialize;
use serde::Serialize;
use uuid::Uuid;

use crate::config::ApiState;
use crate::ltsync::error::{LtError, authenticated};
use crate::ltsync::subscriptions::LtChannel;
use crate::playlists::{MAX_PLAYLIST_VIDEOS, playlist_description, playlist_name, valid_video_ids};

const INVALID_REQUEST: &str = "Invalid request sent.";
const PLAYLIST_NOT_FOUND: &str = "Playlist not found.";
const VIDEO_NOT_FOUND: &str = "Video not found.";
/// The maximum lengths, in chars, of the fields of an incoming v1 video.
pub(crate) const MAX_URL_LEN: usize = 2048;
pub(crate) const MAX_NAME_LEN: usize = 200;
pub(crate) const MAX_TITLE_LEN: usize = 1000;
pub(crate) const MAX_ID_LEN: usize = 64;

/// One playlist of the user as shown by the v1 sync API.
#[derive(Serialize)]
pub(crate) struct LtPlaylist {
    id: Uuid,
    title: String,
    description: String,
    thumbnail_url: Option<String>,
    video_count: i64,
}

/// The response of GET /v1/playlists/{id}.
#[derive(Serialize)]
pub(crate) struct LtPlaylistDetail {
    playlist: LtPlaylist,
    videos: Vec<LtCreateVideo>,
}

/// A playlist video of the v1 sync API, for the append input and the get
/// output.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub(crate) struct LtCreateVideo {
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) thumbnail_url: String,
    pub(crate) duration: i64,
    pub(crate) upload_date: i64,
    pub(crate) uploader: LtChannel,
}

/// The body of POST /v1/playlists and PATCH /v1/playlists/{id}.
#[derive(Deserialize)]
struct PlaylistBody {
    title: Option<String>,
    description: Option<String>,
    thumbnail_url: Option<String>,
}

/// The title, description and thumbnail of the body; 400 when the title is
/// blank or too long or the description is too long.
fn playlist_fields(body: &PlaylistBody) -> Result<(String, String, Option<String>), LtError> {
    let Some(title) = playlist_name(&body.title) else {
        return Err(LtError::bad_request(INVALID_REQUEST));
    };
    let description = match playlist_description(&body.description) {
        Some(description) => description,
        None if body.description.is_some() => return Err(LtError::bad_request(INVALID_REQUEST)),
        None => String::new(),
    };
    Ok((title, description, body.thumbnail_url.clone()))
}

/// The shared limit check for one incoming v1 video; 400 when a field is
/// longer than its limit, values exactly at the limit are accepted.
pub(crate) fn check_video_limits(video: &LtCreateVideo) -> Result<(), LtError> {
    if video.title.chars().count() > MAX_TITLE_LEN
        || video.thumbnail_url.chars().count() > MAX_URL_LEN
        || video
            .uploader
            .avatar
            .as_deref()
            .is_some_and(|avatar| avatar.chars().count() > MAX_URL_LEN)
        || video.uploader.name.chars().count() > MAX_NAME_LEN
        || video.uploader.id.chars().count() > MAX_ID_LEN
    {
        return Err(LtError::bad_request(INVALID_REQUEST));
    }
    Ok(())
}

/// The stored form of an incoming v1 video.
pub(crate) fn create_video_to_v1(video: &LtCreateVideo) -> db::V1Video {
    db::V1Video {
        video_id: video.id.clone(),
        title: Some(video.title.clone()),
        thumbnail_url: Some(video.thumbnail_url.clone()),
        duration: (video.duration >= 0).then_some(video.duration),
        upload_date: Some(video.upload_date),
        uploader_channel_id: Some(video.uploader.id.clone()),
        uploader_name: Some(video.uploader.name.clone()),
        uploader_avatar: video.uploader.avatar.clone(),
        uploader_verified: video.uploader.verified,
    }
}

/// The v1 form of a stored video; the missing fields fall back to their
/// defaults.
pub(crate) fn v1_video_to_create_video(video: &db::V1Video) -> LtCreateVideo {
    LtCreateVideo {
        id: video.video_id.clone(),
        title: video.title.clone().unwrap_or_default(),
        thumbnail_url: video.thumbnail_url.clone().unwrap_or_default(),
        duration: video.duration.unwrap_or(-1),
        upload_date: video.upload_date.unwrap_or(0),
        uploader: LtChannel {
            id: video.uploader_channel_id.clone().unwrap_or_default(),
            name: video.uploader_name.clone().unwrap_or_default(),
            avatar: video.uploader_avatar.clone(),
            verified: video.uploader_verified,
        },
    }
}

/// The /v1 view of a stored playlist row.
fn to_playlist(row: &db::V1Playlist) -> LtPlaylist {
    LtPlaylist {
        id: row.id,
        title: row.name.clone(),
        description: row.description.clone(),
        thumbnail_url: row.thumbnail_url.clone(),
        video_count: row.video_count,
    }
}

/// The user's playlist; 404 when the id is not a uuid or the playlist does
/// not exist or belongs to someone else.
async fn owned_playlist(
    db: &db::Db,
    user_id: Uuid,
    playlist_id: &str,
) -> Result<db::V1Playlist, LtError> {
    let playlist_id =
        Uuid::parse_str(playlist_id).map_err(|_| LtError::not_found(PLAYLIST_NOT_FOUND))?;
    match db.get_playlist_v1(user_id, playlist_id).await {
        Ok(Some(playlist)) => Ok(playlist),
        Ok(None) => Err(LtError::not_found(PLAYLIST_NOT_FOUND)),
        Err(_) => Err(LtError::unavailable("playlist lookup failed")),
    }
}

/// The user's playlists.
pub(crate) async fn ltsync_list_playlists<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
) -> Result<Json<Vec<LtPlaylist>>, LtError> {
    let (db, user) = authenticated(&state, &headers).await?;
    let rows = db
        .list_playlists_v1(user.id)
        .await
        .map_err(|_| LtError::unavailable("playlist lookup failed"))?;
    Ok(Json(rows.iter().map(to_playlist).collect()))
}

/// Create a new empty playlist and return it.
pub(crate) async fn ltsync_create_playlist<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<LtPlaylist>, LtError> {
    let (db, user) = authenticated(&state, &headers).await?;
    let parsed: PlaylistBody =
        serde_json::from_slice(&body).map_err(|_| LtError::bad_request(INVALID_REQUEST))?;
    let (title, description, thumbnail_url) = playlist_fields(&parsed)?;
    let playlist_id = db
        .create_playlist_v1(user.id, &title, &description, thumbnail_url.as_deref())
        .await
        .map_err(|error| LtError::from(crate::playlists::create_failure(&error)))?;
    let Some(row) = db
        .get_playlist_v1(user.id, playlist_id)
        .await
        .map_err(|_| LtError::unavailable("playlist lookup failed"))?
    else {
        return Err(LtError::unavailable("playlist lookup failed"));
    };
    Ok(Json(to_playlist(&row)))
}

/// The playlist and its videos, in stored order.
pub(crate) async fn ltsync_get_playlist<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    Path(playlist_id): Path<String>,
) -> Result<Json<LtPlaylistDetail>, LtError> {
    let (db, user) = authenticated(&state, &headers).await?;
    let owned = owned_playlist(db, user.id, &playlist_id).await?;
    let videos = db
        .list_playlist_videos_v1(owned.id)
        .await
        .map_err(|_| LtError::unavailable("playlist lookup failed"))?;
    let videos = videos.iter().map(v1_video_to_create_video).collect();
    Ok(Json(LtPlaylistDetail {
        playlist: to_playlist(&owned),
        videos,
    }))
}

/// Update the playlist's title, description and thumbnail; 404 when the
/// playlist does not exist or belongs to someone else.
pub(crate) async fn ltsync_update_playlist<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    Path(playlist_id): Path<String>,
    body: Bytes,
) -> Result<Json<LtPlaylist>, LtError> {
    let (db, user) = authenticated(&state, &headers).await?;
    let playlist_id =
        Uuid::parse_str(&playlist_id).map_err(|_| LtError::not_found(PLAYLIST_NOT_FOUND))?;
    let parsed: PlaylistBody =
        serde_json::from_slice(&body).map_err(|_| LtError::bad_request(INVALID_REQUEST))?;
    let (title, description, thumbnail_url) = playlist_fields(&parsed)?;
    let updated = db
        .update_playlist_v1(
            user.id,
            playlist_id,
            &title,
            &description,
            thumbnail_url.as_deref(),
        )
        .await
        .map_err(|_| LtError::unavailable("playlist storage failed"))?;
    if !updated {
        return Err(LtError::not_found(PLAYLIST_NOT_FOUND));
    }
    let Some(row) = db
        .get_playlist_v1(user.id, playlist_id)
        .await
        .map_err(|_| LtError::unavailable("playlist lookup failed"))?
    else {
        return Err(LtError::unavailable("playlist lookup failed"));
    };
    Ok(Json(to_playlist(&row)))
}

/// Delete the playlist; the Piped delete does the same.
pub(crate) async fn ltsync_delete_playlist<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    Path(playlist_id): Path<String>,
) -> Result<(), LtError> {
    let (db, user) = authenticated(&state, &headers).await?;
    let owned = owned_playlist(db, user.id, &playlist_id).await?;
    db.delete_playlist(user.id, owned.id)
        .await
        .map_err(|_| LtError::unavailable("playlist storage failed"))?;
    Ok(())
}

/// Append the videos to the end of the playlist, in input order.
pub(crate) async fn ltsync_add_playlist_videos<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    Path(playlist_id): Path<String>,
    body: Bytes,
) -> Result<(), LtError> {
    let (db, user) = authenticated(&state, &headers).await?;
    let owned = owned_playlist(db, user.id, &playlist_id).await?;
    let videos: Vec<LtCreateVideo> =
        serde_json::from_slice(&body).map_err(|_| LtError::bad_request(INVALID_REQUEST))?;
    // The cap holds for the playlist, as on the Piped add route: what it
    // holds already counts.
    if owned.video_count + videos.len() as i64 > MAX_PLAYLIST_VIDEOS {
        return Err(LtError::bad_request(INVALID_REQUEST));
    }
    let ids: Vec<String> = videos.iter().map(|video| video.id.clone()).collect();
    valid_video_ids(&ids).map_err(LtError::from)?;
    for video in &videos {
        check_video_limits(video)?;
    }
    let stored: Vec<db::V1Video> = videos.iter().map(create_video_to_v1).collect();
    db.append_playlist_videos_v1(owned.id, &stored)
        .await
        .map_err(|_| LtError::unavailable("playlist storage failed"))?;
    Ok(())
}

/// Remove the first occurrence of the video; 404 when the playlist has no
/// such video.
pub(crate) async fn ltsync_remove_playlist_video<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    Path((playlist_id, video_id)): Path<(String, String)>,
) -> Result<(), LtError> {
    let (db, user) = authenticated(&state, &headers).await?;
    let owned = owned_playlist(db, user.id, &playlist_id).await?;
    let removed = db
        .remove_playlist_video_by_id_v1(owned.id, &video_id)
        .await
        .map_err(|_| LtError::unavailable("playlist storage failed"))?;
    if !removed {
        return Err(LtError::not_found(VIDEO_NOT_FOUND));
    }
    Ok(())
}

#[cfg(test)]
#[path = "playlists_tests.rs"]
mod tests;
