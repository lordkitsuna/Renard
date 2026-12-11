//! The public read path of a user playlist: `GET /playlists/{id}` and
//! `GET /nextpage/playlists/{id}` when `{id}` is a playlist UUID (owned by a
//! logged-in user and stored in the database).

use axum::extract::Path;
use axum::extract::Query;
use axum::extract::State;
use axum::response::Json;
use db::PlaylistVideo;
use db::PublicPlaylist;
use extractor::Extractor;
use model::channel::StreamsPage;
use model::playlist::Playlist;
use model::search::ContentItem;
use model::streams::StreamItem;
use uuid::Uuid;

use crate::accounts::NOT_ENABLED;
use crate::api_error::ApiError;
use crate::config::ApiState;
use crate::proxy_images::proxy_playlist;

/// The message returned when a public playlist id does not resolve to a
/// stored playlist. The same text is used for another user's playlist and for
/// a missing one, so the endpoint never reveals whether an id exists.
const PLAYLIST_NOT_FOUND: &str = "Playlist not found.";

/// The public `GET /playlists/{id}` handler for a stored (user) playlist.
pub async fn playlist<E>(
    State(state): State<ApiState<E>>,
    Path(id): Path<String>,
) -> Result<Json<Playlist>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let playlist_id = parse_playlist_id(&id)?;
    let db = state
        .db
        .as_ref()
        .ok_or_else(|| ApiError::not_found(NOT_ENABLED).user_facing())?;
    let playlist = public_playlist(db, playlist_id).await?;
    let videos = db
        .list_playlist_videos(playlist_id)
        .await
        .map_err(|_| ApiError::unavailable("playlist storage failed").user_facing())?;
    let playlist = build_playlist(playlist, videos);
    Ok(Json(proxy_playlist(
        playlist,
        &state.public_url_proxy_base,
        state.hash_secret.as_deref(),
    )))
}

/// The public `GET /nextpage/playlists/{id}` handler for a stored (user)
/// playlist: stored playlists have no pagination, so it returns an empty page.
pub async fn playlist_next<E>(
    State(state): State<ApiState<E>>,
    Path(id): Path<String>,
    Query(_params): Query<crate::playlist::PlaylistNextParams>,
) -> Result<Json<StreamsPage>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let playlist_id = parse_playlist_id(&id)?;
    let db = state
        .db
        .as_ref()
        .ok_or_else(|| ApiError::not_found(NOT_ENABLED).user_facing())?;
    public_playlist(db, playlist_id).await?;
    Ok(Json(StreamsPage {
        nextpage: None,
        related_streams: Vec::new(),
    }))
}

/// Resolves the stored playlist, returning 404 with the shared message when it
/// is missing.
async fn public_playlist(db: &db::Db, playlist_id: Uuid) -> Result<PublicPlaylist, ApiError> {
    db.get_public_playlist(playlist_id)
        .await
        .map_err(|_| ApiError::unavailable("playlist storage failed").user_facing())?
        .ok_or_else(|| ApiError::not_found(PLAYLIST_NOT_FOUND).user_facing())
}

/// Parses a path id as a playlist UUID, or a 404 with the shared message.
fn parse_playlist_id(id: &str) -> Result<Uuid, ApiError> {
    Uuid::parse_str(id).map_err(|_| ApiError::not_found(PLAYLIST_NOT_FOUND).user_facing())
}

/// Builds the Piped `Playlist` body from the stored rows: one stream item per
/// video, the first video's thumbnail as the playlist thumbnail.
fn build_playlist(playlist: PublicPlaylist, videos: Vec<PlaylistVideo>) -> Playlist {
    let thumbnail_url = videos.iter().find_map(|video| video.thumbnail_url.clone());
    let related_streams = videos.iter().map(to_stream_item).collect();
    Playlist {
        name: Some(playlist.name),
        thumbnail_url,
        description: Some(playlist.description),
        banner_url: None,
        nextpage: None,
        uploader: Some(playlist.uploader),
        uploader_url: None,
        uploader_avatar: None,
        videos: playlist.video_count as i32,
        related_streams,
    }
}

/// Maps one stored video snapshot to a stream item; the title falls back to the
/// video id when the snapshot has none.
fn to_stream_item(video: &PlaylistVideo) -> ContentItem {
    let title = video
        .title
        .clone()
        .unwrap_or_else(|| video.video_id.clone());
    ContentItem::Stream(StreamItem {
        url: Some(format!("/watch?v={}", video.video_id)),
        r#type: Some("stream".to_owned()),
        title: Some(title),
        thumbnail: video.thumbnail_url.clone(),
        uploader_name: video.uploader_name.clone(),
        uploader_url: video.uploader_url.clone(),
        uploader_avatar: None,
        uploaded_date: None,
        short_description: None,
        duration: video.duration.unwrap_or(-1),
        views: -1,
        uploaded: -1,
        uploader_verified: false,
        is_short: false,
        is_live: false,
        access: model::streams::ItemAccess::Open,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn video(
        id: &str,
        title: Option<&str>,
        thumbnail: Option<&str>,
        duration: Option<i64>,
    ) -> PlaylistVideo {
        PlaylistVideo {
            position: 0,
            video_id: id.to_owned(),
            title: title.map(str::to_owned),
            uploader_name: Some("uploader".to_owned()),
            uploader_url: Some("/channel/uc".to_owned()),
            thumbnail_url: thumbnail.map(str::to_owned),
            duration,
        }
    }

    fn playlist(videos: Vec<PlaylistVideo>) -> Playlist {
        build_playlist(
            PublicPlaylist {
                id: Uuid::new_v4(),
                name: "mine".to_owned(),
                description: "desc".to_owned(),
                uploader: "owner".to_owned(),
                video_count: videos.len() as i64,
            },
            videos,
        )
    }

    #[test]
    fn maps_videos_to_stream_items() {
        let item = to_stream_item(&video("aBcDeFgHiJk", Some("t"), Some("img"), Some(42)));
        let ContentItem::Stream(item) = item else {
            panic!("expected a stream item");
        };
        assert_eq!(item.url.as_deref(), Some("/watch?v=aBcDeFgHiJk"));
        assert_eq!(item.r#type.as_deref(), Some("stream"));
        assert_eq!(item.title.as_deref(), Some("t"));
        assert_eq!(item.duration, 42);
        assert_eq!(item.views, -1);
        assert_eq!(item.uploaded, -1);
        assert!(!item.is_short);
    }

    #[test]
    fn title_falls_back_to_video_id_and_unknown_fields_are_defaults() {
        let item = to_stream_item(&video("aBcDeFgHiJk", None, None, None));
        let ContentItem::Stream(item) = item else {
            panic!("expected a stream item");
        };
        assert_eq!(item.title.as_deref(), Some("aBcDeFgHiJk"));
        assert_eq!(item.duration, -1);
        assert_eq!(item.thumbnail.as_deref(), None);
    }

    #[test]
    fn playlist_body_uses_owner_and_first_thumbnail() {
        let body = playlist(vec![
            video("a", Some("t1"), Some("first"), None),
            video("b", Some("t2"), Some("second"), None),
        ]);
        assert_eq!(body.name.as_deref(), Some("mine"));
        assert_eq!(body.description.as_deref(), Some("desc"));
        assert_eq!(body.uploader.as_deref(), Some("owner"));
        assert_eq!(body.uploader_url.as_deref(), None);
        assert_eq!(body.banner_url.as_deref(), None);
        assert_eq!(body.nextpage.as_deref(), None);
        assert_eq!(body.videos, 2);
        assert_eq!(body.related_streams.len(), 2);
        assert_eq!(body.thumbnail_url.as_deref(), Some("first"));
    }

    #[test]
    fn empty_playlist_has_no_thumbnail() {
        let body = playlist(Vec::new());
        assert_eq!(body.videos, 0);
        assert!(body.related_streams.is_empty());
        assert_eq!(body.thumbnail_url.as_deref(), None);
    }
}
