//! Video download (api-app-4, A5): `GET /x/download/{videoId}/formats` lists
//! the qualities with their sizes, and `GET /x/download/{videoId}/video?itag=`
//! sends one of them as a file, resumable like the audio download. YouTube
//! keeps picture and sound apart and the server does not join them: an app
//! fetches `/audio` too and plays both files together.

use axum::extract::rejection::QueryRejection;
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::response::{Json, Response};
use extractor::Extractor;
use model::streams::{PipedStream, Streams};
use model::video_id::VideoId;
use serde::{Deserialize, Serialize};

use crate::api_error::ApiError;
use crate::audio_download::{choose_audio, download_client, has_bytes, send_file};
use crate::client_addr::PeerAddr;
use crate::config::ApiState;

/// One file that can be downloaded.
#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Format {
    itag: i32,
    /// With the codec, as players take it.
    mime_type: String,
    /// Bits per second.
    bitrate: Option<i32>,
    /// Bytes.
    size: i64,
    /// Pixels; only of a video.
    #[serde(skip_serializing_if = "Option::is_none")]
    width: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    height: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    fps: Option<i32>,
}

impl Format {
    fn of(stream: &PipedStream) -> Self {
        let known = |value: i32| (value > 0).then_some(value);
        let essence = stream.mime_type.as_deref().unwrap_or_default();
        let mime_type = match stream.codec.as_deref() {
            Some(codec) if !codec.is_empty() && !essence.contains("codecs=") => {
                format!("{essence}; codecs=\"{codec}\"")
            }
            _ => essence.to_owned(),
        };
        Self {
            itag: stream.itag,
            mime_type,
            bitrate: known(stream.bitrate),
            size: stream.content_length,
            width: known(stream.width),
            height: known(stream.height),
            fps: known(stream.fps),
        }
    }
}

/// What can be downloaded of a video.
#[derive(Debug, Serialize)]
pub(crate) struct Formats {
    title: Option<String>,
    /// Without sound, the largest picture first.
    video: Vec<Format>,
    /// What `/x/download/{videoId}/audio` sends when no itag is given.
    audio: Option<Format>,
}

fn is_download(stream: &PipedStream) -> bool {
    stream.video_only && has_bytes(stream)
}

/// The downloadable videos, the largest picture first.
fn videos(streams: &[PipedStream]) -> Vec<Format> {
    let mut formats: Vec<Format> = streams
        .iter()
        .filter(|stream| is_download(stream))
        .map(Format::of)
        .collect();
    formats.sort_by_key(|format| std::cmp::Reverse((format.height, format.fps, format.bitrate)));
    formats
}

async fn recorded<E>(state: &ApiState<E>, video_id: &str) -> Result<Streams, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let id =
        VideoId::try_new(video_id).map_err(|_| ApiError::invalid_request("invalid video id"))?;
    let streams = state.extractor.streams(&id).await?;
    if streams.livestream {
        return Err(ApiError::invalid_request(
            "live streams cannot be downloaded",
        ));
    }
    Ok(streams)
}

/// `GET /x/download/{videoId}/formats`.
pub(crate) async fn download_formats<E>(
    State(state): State<ApiState<E>>,
    Path(video_id): Path<String>,
) -> Result<Json<Formats>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let streams = recorded(&state, &video_id).await?;
    Ok(Json(Formats {
        video: videos(&streams.video_streams),
        audio: choose_audio(&streams.audio_streams, None).map(Format::of),
        title: streams.title,
    }))
}

/// The query parameters of the video download.
#[derive(Debug, Deserialize)]
pub(crate) struct VideoParams {
    /// One of the formats listed.
    itag: i32,
}

/// `GET /x/download/{videoId}/video?itag=<n>`: 400 bad id or itag, 404 no
/// such format, 416 bad range, 429 when the client address already runs
/// a download, 503 when the server's download slots are taken.
pub(crate) async fn video_download<E>(
    State(state): State<ApiState<E>>,
    peer: PeerAddr,
    Path(video_id): Path<String>,
    params: Result<Query<VideoParams>, QueryRejection>,
    headers: HeaderMap,
) -> Result<Response, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let Query(params) = params.map_err(|_| ApiError::invalid_request("invalid itag"))?;
    let streams = recorded(&state, &video_id).await?;
    let stream = streams
        .video_streams
        .iter()
        .find(|stream| stream.itag == params.itag && is_download(stream))
        .ok_or_else(|| ApiError::not_found("no such format"))?;
    let mime = stream.mime_type.as_deref().unwrap_or_default();
    let extension = if mime.starts_with("video/webm") {
        "webm"
    } else {
        "mp4"
    };
    let client = download_client(&state, &headers, peer);
    send_file(
        stream,
        streams.title.as_deref(),
        extension,
        &headers,
        &state.client_caps.downloads,
        &client,
    )
}

#[cfg(test)]
#[path = "video_download_tests.rs"]
mod video_download_tests;
