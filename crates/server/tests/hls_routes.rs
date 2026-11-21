//! Route tests for the HLS endpoints `GET /x/hls/{videoId}.m3u8` (master)
//! and `GET /x/hls/{videoId}/{itag}.m3u8` (media playlist): content type and
//! caching, the `maxHeight` filter, the no-H.264 404, the live redirect and
//! validation errors.

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Request, StatusCode, header};
use extractor::ExtractError;
use extractor::Extractor;
use model::channel::{Channel, ChannelTabPage, StreamsPage};
use model::comments::CommentsPage;
use model::music_search::MusicSearchKind;
use model::playlist::Playlist;
use model::search::{SearchFilter, SearchResult};
use model::streams::{PipedStream, Streams};
use model::video_id::VideoId;
use relay::RelayConfig;
use server::app::app;
use server::server_config::ServerConfig;
use tower::ServiceExt;

const ID: &str = "aaaaaaaaaaa";
const ID_LIVE: &str = "bbbbbbbbbbb";
const ID_NO_H264: &str = "ccccccccccc";
const ID_NOT_FOUND: &str = "ddddddddddd";
const ID_THROTTLED: &str = "eeeeeeeeeee";

/// The HLS double: `[ID]` has two H.264 variants, `[ID_LIVE]` is a live
/// stream, `[ID_NO_H264]` has only a VP9 variant, `[ID_THROTTLED]` fails
/// with a throttle and the rest are missing.
struct HlsTestExtractor;

impl Extractor for HlsTestExtractor {
    async fn streams(&self, video_id: &VideoId) -> Result<Streams, ExtractError> {
        match video_id.as_str() {
            ID => Ok(streams()),
            ID_LIVE => Ok(Streams {
                livestream: true,
                hls: Some("https://raw.example.com/live.m3u8".to_string()),
                ..streams()
            }),
            ID_NO_H264 => Ok(Streams {
                video_streams: vec![vp9()],
                audio_streams: vec![],
                ..streams()
            }),
            ID_THROTTLED => Err(ExtractError::Throttled),
            _ => Err(ExtractError::NotFound),
        }
    }

    async fn comments(&self, _video_id: &VideoId) -> Result<CommentsPage, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn comments_next(
        &self,
        _video_id: &VideoId,
        _nextpage: &str,
    ) -> Result<CommentsPage, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn search(
        &self,
        _query: &str,
        _filter: SearchFilter,
    ) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn search_next(&self, _token: &str) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn music_search(
        &self,
        _query: &str,
        _kind: MusicSearchKind,
    ) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn music_search_next(&self, _token: &str) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn suggestions(&self, _query: &str) -> Result<Vec<String>, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn channel(&self, _id: &str) -> Result<Channel, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn channel_by_name(&self, _name: &str) -> Result<Channel, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn channel_next(&self, _id: &str, _nextpage: &str) -> Result<StreamsPage, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn channel_tab(
        &self,
        _data: &str,
        _nextpage: Option<&str>,
    ) -> Result<ChannelTabPage, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn playlist(&self, _id: &str) -> Result<Playlist, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn playlist_next(&self, _id: &str, _nextpage: &str) -> Result<StreamsPage, ExtractError> {
        Err(ExtractError::NotFound)
    }
}

/// One video-only adaptive H.264 stream with a raw upstream URL.
fn video_stream(itag: i32, height: i32, bitrate: i32) -> PipedStream {
    PipedStream {
        url: Some(format!("https://www.youtube.com/videoplayback?itag={itag}")),
        mime_type: Some("video/mp4".into()),
        codec: Some("avc1.640028".into()),
        video_only: true,
        itag,
        bitrate,
        init_start: 0,
        init_end: 999,
        index_start: 1000,
        index_end: 2000,
        width: (height * 16) / 9,
        height,
        fps: 30,
        ..Default::default()
    }
}

/// One VP9 video-only stream: not offered in the HLS master.
fn vp9() -> PipedStream {
    PipedStream {
        url: Some("https://www.youtube.com/videoplayback?itag=251".to_string()),
        mime_type: Some("video/webm".into()),
        codec: Some("vp09.00.10.08".into()),
        video_only: true,
        itag: 251,
        bitrate: 3_000_000,
        init_start: 0,
        init_end: 999,
        index_start: 1000,
        index_end: 2000,
        width: 1920,
        height: 1080,
        fps: 60,
        ..Default::default()
    }
}

/// One audio-only adaptive AAC stream with a raw upstream URL.
fn audio_stream(itag: i32) -> PipedStream {
    PipedStream {
        url: Some(format!("https://www.youtube.com/videoplayback?itag={itag}")),
        mime_type: Some("audio/mp4".into()),
        codec: Some("mp4a.40.2".into()),
        video_only: false,
        itag,
        bitrate: 128_000,
        init_start: 0,
        init_end: 99,
        index_start: 100,
        index_end: 200,
        ..Default::default()
    }
}

/// The streams of the test video: two H.264 variants and one AAC track.
fn streams() -> Streams {
    Streams {
        title: Some("Test Video".to_string()),
        duration: 600,
        video_streams: vec![
            video_stream(137, 720, 2_500_000),
            video_stream(136, 360, 500_000),
        ],
        audio_streams: vec![audio_stream(140)],
        ..Streams::default()
    }
}

/// The router of the server with the HLS double and no account database.
fn router() -> Router {
    app(
        &ServerConfig::default(),
        HlsTestExtractor,
        RelayConfig::default(),
    )
}

/// Sends the request to the router with a `Host: localhost` header and
/// returns the status, the response headers and the body text.
async fn send(router: Router, path: &str) -> (StatusCode, HeaderMap, String) {
    let request = Request::builder()
        .method("GET")
        .uri(path)
        .header(header::HOST, "localhost")
        .body(Body::empty())
        .expect("the request builds");
    let response = router.oneshot(request).await.expect("the request succeeds");
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = to_bytes(response.into_body(), 64 * 1024)
        .await
        .expect("the body reads");
    (
        status,
        headers,
        String::from_utf8_lossy(&bytes).into_owned(),
    )
}

#[tokio::test]
async fn hls_master_ok_has_content_type_and_cache() {
    let (status, headers, body) = send(router(), &format!("/x/hls/{ID}.m3u8")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        headers
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok()),
        Some("application/vnd.apple.mpegurl")
    );
    assert_eq!(
        headers
            .get(header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok()),
        Some("private, max-age=600")
    );
    assert!(body.starts_with("#EXTM3U\n"), "the body is an M3U8: {body}");
    assert_eq!(body.matches("#EXT-X-STREAM-INF:").count(), 2);
    assert!(body.contains("RESOLUTION=1280x720"));
    assert!(body.contains("CODECS=\"avc1.640028,mp4a.40.2\""));
    assert!(body.contains("FRAME-RATE=30"));
    assert!(body.contains("#EXT-X-MEDIA:TYPE=AUDIO"));
    assert!(body.contains("DEFAULT=YES"));
    assert!(body.contains("AUTOSELECT=YES"));
    assert!(body.contains(&format!("/x/hls/{ID}/137.m3u8")));
    // The audio rendition points at its own media playlist.
    assert!(body.contains(&format!("/x/hls/{ID}/140.m3u8")));
    assert!(
        !body.contains("youtube.com/videoplayback"),
        "no raw upstream URL: {body}"
    );
}

#[tokio::test]
async fn hls_master_max_height_drops_taller_variants() {
    let (status, _headers, body) = send(router(), &format!("/x/hls/{ID}.m3u8?maxHeight=360")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains(&format!("/x/hls/{ID}/136.m3u8")));
    assert!(!body.contains(&format!("/x/hls/{ID}/137.m3u8")));
}

#[tokio::test]
async fn hls_master_without_h264_is_404() {
    let (status, _headers, body) = send(router(), &format!("/x/hls/{ID_NO_H264}.m3u8")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(body.contains("no H.264 variant"), "{body}");
}

#[tokio::test]
async fn hls_master_invalid_id_is_400() {
    let (status, _headers, _body) = send(router(), "/x/hls/xxxxxxxxxx!.m3u8").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn hls_master_not_found_is_404() {
    let (status, _headers, _body) = send(router(), &format!("/x/hls/{ID_NOT_FOUND}.m3u8")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn hls_master_throttled_is_503() {
    let (status, _headers, _body) = send(router(), &format!("/x/hls/{ID_THROTTLED}.m3u8")).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
}

#[tokio::test]
async fn hls_master_live_redirects_307_to_proxy() {
    let (status, headers, _body) = send(router(), &format!("/x/hls/{ID_LIVE}.m3u8")).await;
    assert_eq!(status, StatusCode::TEMPORARY_REDIRECT);
    let location = headers
        .get(header::LOCATION)
        .and_then(|v| v.to_str().ok())
        .expect("the redirect has a Location");
    assert!(
        location.contains("/proxy/"),
        "the live playlist is proxied: {location}"
    );
    assert!(
        !location.starts_with("https://raw.example.com"),
        "no raw upstream URL: {location}"
    );
}

#[tokio::test]
async fn hls_media_live_is_404() {
    let (status, _headers, body) = send(router(), &format!("/x/hls/{ID_LIVE}/137.m3u8")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(body.contains("this video is live"), "{body}");
}

#[tokio::test]
async fn hls_media_unknown_itag_is_404() {
    let (status, _headers, body) = send(router(), &format!("/x/hls/{ID}/999.m3u8")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(body.contains("no such variant"), "{body}");
}

#[tokio::test]
async fn hls_media_invalid_suffix_is_400() {
    for path in [format!("/x/hls/{ID}/137"), format!("/x/hls/{ID}/abc.m3u8")] {
        let (status, _headers, _body) = send(router(), &path).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{path} is a 400");
    }
}

#[tokio::test]
#[ignore = "requires network access to YouTube"]
async fn net_hls_master_and_media_playlist() {
    let storage_dir =
        std::env::temp_dir().join(format!("rustpiped-live-hls-{}", std::process::id()));
    let extractor =
        extractor::RustyPipeExtractor::new(&storage_dir).expect("the extractor is created");
    let config = ServerConfig::default();
    let router = app(&config, extractor, RelayConfig::default());
    let response = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/x/hls/dQw4w9WgXcQ.m3u8")
                .body(Body::empty())
                .expect("request builds"),
        )
        .await
        .expect("request succeeds");
    assert_eq!(response.status(), StatusCode::OK, "the master is 200");
    let master_bytes = to_bytes(response.into_body(), 1 << 20)
        .await
        .expect("body reads");
    let master = String::from_utf8_lossy(&master_bytes);
    let variant = master
        .lines()
        .find(|line| !line.starts_with('#') && line.ends_with(".m3u8"))
        .expect("the master lists a variant");
    let path = variant
        .strip_prefix(config.public_url.base().as_str())
        .unwrap_or(variant);
    let response = router
        .clone()
        .oneshot(
            Request::builder()
                .uri(path)
                .body(Body::empty())
                .expect("request builds"),
        )
        .await
        .expect("request succeeds");
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "the media playlist is 200"
    );
    let media_bytes = to_bytes(response.into_body(), 1 << 20)
        .await
        .expect("body reads");
    let media = String::from_utf8_lossy(&media_bytes);
    assert!(
        media.contains("#EXT-X-VERSION:7"),
        "the media is HLS v7: {media}"
    );
    assert!(media.contains("#EXT-X-MAP"), "the media has a map: {media}");
    assert!(media.contains("#EXT-X-ENDLIST"), "the media ends: {media}");
    assert!(
        media.lines().any(|line| line.starts_with("#EXTINF:")),
        "the media has at least one segment: {media}"
    );
    let audio_line = master
        .lines()
        .find(|line| line.starts_with("#EXT-X-MEDIA:TYPE=AUDIO") && line.contains("DEFAULT=YES"))
        .expect("the master lists a default audio rendition");
    let audio_uri = audio_line
        .split("URI=\"")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .expect("the audio rendition has a URI");
    let audio_path = audio_uri
        .strip_prefix(config.public_url.base().as_str())
        .unwrap_or(audio_uri);
    let response = router
        .oneshot(
            Request::builder()
                .uri(audio_path)
                .body(Body::empty())
                .expect("request builds"),
        )
        .await
        .expect("request succeeds");
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "the audio playlist is 200"
    );
    let audio_bytes = to_bytes(response.into_body(), 1 << 20)
        .await
        .expect("body reads");
    let audio = String::from_utf8_lossy(&audio_bytes);
    assert!(
        audio.lines().any(|line| line.starts_with("#EXTINF:")),
        "the audio playlist has at least one segment: {audio}"
    );
    let sample = format!(
        "{}\n--- first 8 media lines ---\n{}\n--- audio rendition line ---\n{}\n--- first 6 audio lines ---\n{}\n",
        master.lines().take(12).collect::<Vec<_>>().join("\n"),
        media.lines().take(8).collect::<Vec<_>>().join("\n"),
        audio_line,
        audio.lines().take(6).collect::<Vec<_>>().join("\n")
    );
    if let Err(error) = std::fs::create_dir_all(".agent-tmp") {
        eprintln!("creating the sample dir failed: {error}");
    }
    if let Err(error) = std::fs::write(".agent-tmp/hls-sample.txt", sample) {
        eprintln!("writing the HLS sample failed: {error}");
    }
    let _ = std::fs::remove_dir_all(&storage_dir);
}
