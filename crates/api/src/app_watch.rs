//! `GET /x/app/v1/watch/{videoId}` (api-app-3, A3): what a watch screen
//! needs, in one answer, fetched as the viewer (`viewer_streams`).
//! Comments and the transcript are separate, later requests.
//!
//! SponsorBlock, DeArrow and the dislike estimate are extras from other
//! servers: they are fetched next to the video, and left out rather than
//! waited for or reported when they fail.

use std::time::Duration;

use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::Json;
use extractor::Extractor;
use model::VideoId;
use model::streams::{ChapterSegment, PreviewFrames, StreamItem, Streams, Subtitle};
use serde::Serialize;
use serde_json::Value;

use crate::accounts::{NOT_ENABLED, authenticate};
use crate::api_error::ApiError;
use crate::config::ApiState;
use crate::proxy_images::proxy_image_str;
use crate::stream_urls::proxy_streams;
use crate::viewer_streams::viewer_streams;
use crate::x_feed::{now_millis, stream_kind};

/// How long the extras may take, counted from the start of the request.
const EXTRAS_TIMEOUT: Duration = Duration::from_secs(4);

/// Every SponsorBlock category; which ones to skip is the app's setting.
const CATEGORIES: [&str; 8] = [
    "sponsor",
    "selfpromo",
    "interaction",
    "intro",
    "outro",
    "preview",
    "music_offtopic",
    "filler",
];

/// The answer.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Watch {
    id: String,
    /// `video`, `live` or `upcoming`.
    kind: &'static str,
    title: Option<String>,
    description: Option<String>,
    thumbnail: Option<String>,
    channel: Channel,
    /// Seconds.
    duration: i64,
    views: i64,
    likes: i64,
    dislikes: i64,
    /// Unix milliseconds; the planned start of an upcoming video.
    uploaded: i64,
    /// Null when there is nothing to play (an upcoming video).
    media: Option<Media>,
    chapters: Vec<ChapterSegment>,
    preview_frames: Vec<PreviewFrames>,
    subtitles: Vec<Subtitle>,
    loudness_db: Option<f32>,
    /// Where the user stopped, in seconds; null when not in the history.
    position: Option<i64>,
    chat: Option<Chat>,
    /// What autoplay plays outside a playlist.
    up_next: Option<String>,
    related: Vec<StreamItem>,
    /// SponsorBlock's segments; null when it did not answer.
    segments: Option<Value>,
    /// DeArrow's entry for the video; null when it did not answer.
    de_arrow: Option<Value>,
}

/// The channel of the video.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Channel {
    id: Option<String>,
    name: Option<String>,
    avatar: Option<String>,
    verified: bool,
    subscribers: i64,
}

/// Where the player gets the video.
#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct Media {
    /// `dash` or `hls`.
    r#type: &'static str,
    url: String,
    /// A manifest of plain links, to try once if `url` stops working.
    fallback_url: Option<String>,
}

/// The YouTube chat that belongs to the video.
#[derive(Debug, PartialEq, Serialize)]
struct Chat {
    /// `live` (server-sent events) or `replay` (pages).
    r#type: &'static str,
    url: String,
}

/// The source the web player would pick (`shakaSource` in `player.js`): HLS
/// for a live stream and where there is nothing else, else the manifest.
fn media(streams: &Streams, kind: &str, id: &str, public_url: &str) -> Option<Media> {
    let hls_only = streams.hls.is_some()
        && streams.video_streams.is_empty()
        && streams.audio_streams.is_empty()
        && streams.server_abr_streaming_url.is_none();
    if streams.livestream || hls_only {
        return streams.hls.clone().map(|url| Media {
            r#type: "hls",
            url,
            fallback_url: None,
        });
    }
    if kind == "upcoming" {
        return None;
    }
    let url = format!("{public_url}/x/dash/{id}.mpd");
    Some(Media {
        r#type: "dash",
        fallback_url: Some(format!("{url}?plain=1")),
        url,
    })
}

fn chat(streams: &Streams, id: &str, public_url: &str) -> Option<Chat> {
    if streams.livestream {
        Some(Chat {
            r#type: "live",
            url: format!("{public_url}/x/chat/youtube/{id}"),
        })
    } else if streams.was_live {
        Some(Chat {
            r#type: "replay",
            url: format!("{public_url}/x/chat/youtube/replay/{id}"),
        })
    } else {
        None
    }
}

/// The first related video that is not `current`.
fn up_next(related: &[StreamItem], current: &str) -> Option<String> {
    related
        .iter()
        .filter_map(|item| item.url.as_deref()?.strip_prefix("/watch?v="))
        .filter_map(|rest| rest.split('&').next())
        .find(|id| *id != current && VideoId::try_new(id).is_ok())
        .map(str::to_owned)
}

/// The answers of the other servers about one video.
#[derive(Default)]
struct Extras {
    segments: Option<Value>,
    de_arrow: Option<Value>,
    rating: Option<f64>,
}

async fn extras<E>(state: &ApiState<E>, id: &VideoId) -> Extras {
    let segments = async {
        let categories = CATEGORIES.map(str::to_owned);
        let answer = state
            .sponsorblock
            .sponsors(id.as_str(), &categories, None)
            .await
            .ok()?;
        // A video without segments is answered with an empty object.
        let none = || Value::Array(Vec::new());
        Some(answer.get("segments").cloned().unwrap_or_else(none))
    };
    let de_arrow = async {
        let ids = [id.as_str().to_owned()];
        let rewrite = |url: &str| {
            proxy_image_str(
                url,
                &state.public_url_proxy_base,
                state.hash_secret.as_deref(),
            )
        };
        state.dearrow.dearrow(&ids, rewrite).await.remove(&ids[0])
    };
    let rating = async {
        if state.ryd.enabled() {
            state.ryd.rating(id.as_str()).await
        } else {
            None
        }
    };
    let (segments, de_arrow, rating) = tokio::join!(
        tokio::time::timeout(EXTRAS_TIMEOUT, segments),
        tokio::time::timeout(EXTRAS_TIMEOUT, de_arrow),
        tokio::time::timeout(EXTRAS_TIMEOUT, rating),
    );
    Extras {
        segments: segments.ok().flatten(),
        de_arrow: de_arrow.ok().flatten().filter(|entry| !entry.is_null()),
        rating: rating.ok().flatten(),
    }
}

/// `GET /x/app/v1/watch/{videoId}`.
pub(crate) async fn app_watch<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    Path(video_id): Path<String>,
) -> Result<Json<Watch>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let (user, _source) = authenticate(&state, &headers).await?;
    let database = state
        .db
        .as_ref()
        .ok_or_else(|| ApiError::not_found(NOT_ENABLED))?;
    let id =
        VideoId::try_new(&video_id).map_err(|_| ApiError::invalid_request("invalid video ID"))?;
    let (viewer, extras, watched) = tokio::join!(
        viewer_streams(&state, &headers, &id),
        extras(&state, &id),
        database.get_watch(user.id, id.as_str()),
    );
    let viewer = viewer.map_err(|error| ApiError::from(error).with_reason_status())?;
    let watched = watched.map_err(|_| ApiError::service_unavailable("history lookup failed"))?;
    let streams = proxy_streams(
        viewer.streams,
        &state.public_url_proxy_base,
        state.hash_secret.as_deref(),
    );
    Ok(Json(bundle(
        streams,
        extras,
        &id,
        watched.map(|row| row.position_seconds),
        &state.public_url,
    )))
}

fn bundle(
    streams: Streams,
    extras: Extras,
    id: &VideoId,
    position: Option<i64>,
    public_url: &str,
) -> Watch {
    let id = id.as_str();
    let kind = stream_kind(&streams, now_millis());
    let estimate = || relay::dislikes_from_rating(streams.likes, extras.rating?);
    let dislikes = if streams.dislikes < 0 && streams.likes >= 0 {
        estimate().unwrap_or(streams.dislikes)
    } else {
        streams.dislikes
    };
    let channel_id = streams
        .uploader_url
        .as_deref()
        .and_then(|url| url.strip_prefix("/channel/"))
        .filter(|id| !id.is_empty())
        .map(str::to_owned);
    Watch {
        id: id.to_owned(),
        kind,
        media: media(&streams, kind, id, public_url),
        chat: chat(&streams, id, public_url),
        up_next: up_next(&streams.related_streams, id),
        dislikes,
        channel: Channel {
            id: channel_id,
            name: streams.uploader,
            avatar: streams.uploader_avatar,
            verified: streams.uploader_verified,
            subscribers: streams.uploader_subscriber_count,
        },
        title: streams.title,
        description: streams.description,
        thumbnail: streams.thumbnail_url,
        duration: streams.duration,
        views: streams.views,
        likes: streams.likes,
        uploaded: streams.uploaded,
        chapters: streams.chapters,
        preview_frames: streams.preview_frames,
        subtitles: streams.subtitles,
        loudness_db: streams.loudness_db,
        position,
        related: streams.related_streams,
        segments: extras.segments,
        de_arrow: extras.de_arrow,
    }
}

#[cfg(test)]
#[path = "app_watch_tests.rs"]
mod app_watch_tests;
