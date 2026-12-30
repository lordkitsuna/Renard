//! GET /x/hls/{videoId}.m3u8: a Piped-compatible HLS master playlist for the
//! fMP4 (H.264/AAC) adaptive streams of a video, and
//! GET /x/hls/{videoId}/{itag}.m3u8: the byte-range media playlist of one
//! video variant, built from the fMP4 `sidx` box. The client downloads the
//! media in byte ranges from the proxy, so the playlist only carries offsets.
//! Live videos have no fMP4 `sidx`, so the master URL 307-redirects to the
//! proxied upstream HLS playlist instead.

use std::sync::Arc;
use std::sync::OnceLock;
use std::time::Duration;

use axum::body::Body;
use axum::extract::Path;
use axum::extract::Query;
use axum::extract::State;
use axum::http::StatusCode;
use axum::http::header;
use axum::response::Response;
use extractor::Extractor;
use model::streams::PipedStream;
use model::streams::Streams;
use model::video_id::VideoId;
use moka::future::Cache;
use serde::Deserialize;

use crate::api_error::ApiError;
use crate::config::ApiState;
use crate::stream_urls::proxy_streams;

pub(crate) mod sidx;

const HLS_CONTENT_TYPE: &str = "application/vnd.apple.mpegurl";
const HLS_CACHE_CONTROL: &str = "private, max-age=600";
/// The parsed `sidx` cache lives as long as the extractor's stream cache.
const SIDX_TTL: Duration = Duration::from_secs(4 * 60 * 60);

/// The `sidx` cache of the process: the raw upstream URL of an adaptive video
/// stream, keyed to the parsed box. The box is stable per media file, so a
/// long TTL avoids re-fetching it for the lifetime of the process.
static SIDX_CACHE: OnceLock<Cache<String, Arc<sidx::Sidx>>> = OnceLock::new();

/// The shared `sidx` cache, built once.
fn sidx_cache() -> &'static Cache<String, Arc<sidx::Sidx>> {
    SIDX_CACHE.get_or_init(|| {
        moka::future::Cache::builder()
            .time_to_live(SIDX_TTL)
            .build()
    })
}

/// Fetches the fMP4 `sidx` box of `stream` (a byte range of the upstream
/// media file) and parses it, using the process-wide cache.
async fn sidx_for(stream: &PipedStream) -> Result<Arc<sidx::Sidx>, ApiError> {
    let url = stream
        .url
        .clone()
        .ok_or_else(|| ApiError::unavailable("stream has no URL"))?;
    if let Some(cached) = sidx_cache().get(&url).await {
        return Ok(cached);
    }
    let start = stream.index_start.max(0) as u64;
    let end = stream.index_end.max(0) as u64;
    // The URL comes from YouTube's answer: only the proxy's allowed hosts
    // (YouTube's own) over https are fetched, as for redirects.
    let allowed = proxy::ProxyConfig::default().allowed_domains;
    if !upstream_allowed(&url, &allowed) {
        return Err(ApiError::upstream("the stream is not on an allowed host"));
    }
    // The api state carries no HTTP client, so the proxy client is built per
    // cache miss; a box is fetched at most once per stream per TTL.
    let client = proxy::client(&allowed);
    let bytes = client
        .get(&url)
        .header("Range", format!("bytes={start}-{end}"))
        .send()
        .await
        .map_err(|_| ApiError::upstream("failed to fetch the sidx box"))?
        .bytes()
        .await
        .map_err(|_| ApiError::upstream("failed to read the sidx box"))?;
    let parsed =
        sidx::parse(&bytes).map_err(|_| ApiError::upstream("the sidx box could not be parsed"))?;
    let sidx = Arc::new(parsed);
    sidx_cache().insert(url, sidx.clone()).await;
    Ok(sidx)
}

/// Whether the server may fetch `url`: https on one of `allowed`.
fn upstream_allowed(url: &str, allowed: &[String]) -> bool {
    url::Url::parse(url).is_ok_and(|parsed| proxy::redirect_allowed(&parsed, allowed))
}

/// The codec family of `codec`: the part before the first dot (e.g. `avc1`
/// from `avc1.640028`, `mp4a` from `mp4a.40.2`).
fn codec_family(codec: Option<&str>) -> Option<&str> {
    codec.and_then(|codec| codec.split('.').next())
}

/// True when `codec` names an H.264 video stream.
fn is_h264(codec: Option<&str>) -> bool {
    matches!(codec_family(codec), Some("avc1") | Some("h264"))
}

/// True when `codec` names an AAC audio stream.
fn is_aac(codec: Option<&str>) -> bool {
    codec_family(codec) == Some("mp4a")
}

/// The bit-rate of a stream in bits per second; unknown reads as 0.
fn bitrate(stream: &PipedStream) -> i64 {
    stream.bitrate.max(0) as i64
}

/// The HLS master playlist of `streams` for the video at `public_url/x/hls/`.
/// `max_height`, when set, drops taller variants. `None` when there is no
/// H.264 variant.
fn build_master(
    streams: &Streams,
    video_id: &str,
    public_url: &str,
    max_height: Option<i32>,
) -> Option<String> {
    let mut variants: Vec<&PipedStream> = streams
        .video_streams
        .iter()
        .filter(|stream| stream.video_only && is_h264(stream.codec.as_deref()))
        .collect();
    if let Some(max) = max_height {
        variants.retain(|stream| stream.height <= max);
    }
    if variants.is_empty() {
        return None;
    }
    variants.sort_by_key(|stream| stream.height);

    let aac: Vec<&PipedStream> = streams
        .audio_streams
        .iter()
        .filter(|stream| is_aac(stream.codec.as_deref()))
        .collect();
    let default_audio = aac.iter().max_by_key(|stream| stream.bitrate);
    let audio_bitrate = default_audio.map(|stream| bitrate(stream)).unwrap_or(0);
    let default_audio_codec = default_audio
        .and_then(|stream| stream.codec.clone())
        .unwrap_or_else(|| "mp4a.40.2".to_string());

    let mut out = String::from("#EXTM3U\n");
    if let Some(default) = default_audio {
        for (index, track) in aac.iter().enumerate() {
            let is_default = track.itag == default.itag;
            out.push_str(&format!(
                "#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"main\",NAME=\"AAC {}\",DEFAULT={},AUTOSELECT=YES,URI=\"{}/x/hls/{}/{}.m3u8\"\n",
                index + 1,
                if is_default { "YES" } else { "NO" },
                public_url,
                video_id,
                track.itag
            ));
        }
    }
    for stream in &variants {
        let vcodec = stream
            .codec
            .clone()
            .unwrap_or_else(|| "avc1.4d401e".to_string());
        let combined = if aac.is_empty() {
            vcodec
        } else {
            format!("{},{}", vcodec, default_audio_codec)
        };
        let mut line = format!(
            "#EXT-X-STREAM-INF:BANDWIDTH={}",
            bitrate(stream) + audio_bitrate
        );
        if stream.width > 0 && stream.height > 0 {
            line.push_str(&format!(",RESOLUTION={}x{}", stream.width, stream.height));
        }
        line.push_str(&format!(",CODECS=\"{}\"", combined));
        if stream.fps > 0 {
            line.push_str(&format!(",FRAME-RATE={}", stream.fps));
        }
        if !aac.is_empty() {
            line.push_str(",AUDIO=\"main\"");
        }
        line.push('\n');
        out.push_str(&line);
        out.push_str(&format!(
            "{}/x/hls/{}/{}.m3u8\n",
            public_url, video_id, stream.itag
        ));
    }
    Some(out)
}

/// The byte-range media playlist of the video variant `stream` given its
/// parsed `sidx`, whose media file the client reaches at `media_url`.
fn build_media(stream: &PipedStream, sidx: &sidx::Sidx, media_url: &str) -> String {
    let init_len = (stream.init_end.saturating_sub(stream.init_start)) as u64 + 1;
    // The box's offsets are relative to the first byte after the index
    // range; the parser already folded in the box's first offset.
    let base = (stream.index_end.max(0) as u64).saturating_add(1);
    let target_duration = sidx.segments.iter().fold(0.0f64, |max, seg| {
        max.max(seg.duration_secs(sidx.timescale))
    });
    let mut out = String::from("#EXTM3U\n");
    out.push_str("#EXT-X-VERSION:7\n");
    out.push_str("#EXT-X-PLAYLIST-TYPE:VOD\n");
    out.push_str(&format!(
        "#EXT-X-TARGETDURATION:{}\n",
        target_duration.ceil() as u32
    ));
    out.push_str(&format!(
        "#EXT-X-MAP:URI=\"{}\",BYTERANGE={}@{}\n",
        media_url,
        init_len,
        stream.init_start.max(0)
    ));
    for segment in &sidx.segments {
        out.push_str(&format!(
            "#EXTINF:{:.3},\n",
            segment.duration_secs(sidx.timescale)
        ));
        out.push_str(&format!(
            "#EXT-X-BYTERANGE:{}@{}\n",
            segment.size,
            base.saturating_add(segment.offset)
        ));
    }
    out.push_str("#EXT-X-ENDLIST\n");
    out
}

/// The `maxHeight=N` query of the master playlist request.
#[derive(Deserialize)]
pub(crate) struct MasterQuery {
    #[serde(rename = "maxHeight")]
    max_height: Option<i32>,
}

/// The 200 response of a playlist: the given body with the HLS content type
/// and a private cache of the playlist.
fn playlist_response(body: String) -> Response {
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, HLS_CONTENT_TYPE)
        .header(header::CACHE_CONTROL, HLS_CACHE_CONTROL)
        .body(Body::from(body))
        .expect("static headers and a string body always build")
}

/// The 307 response that points a live playlist at the proxied upstream HLS.
fn live_redirect(location: String) -> Response {
    Response::builder()
        .status(StatusCode::TEMPORARY_REDIRECT)
        .header(header::LOCATION, location)
        .body(Body::empty())
        .expect("static headers and an empty body always build")
}

/// The GET /x/hls/{videoId}.m3u8 handler: the master playlist of the H.264
/// variants of a video, or a 307 redirect to the proxied upstream HLS for a
/// live video. A 404 when there is no H.264 variant.
pub async fn hls_master<E>(
    State(state): State<ApiState<E>>,
    Query(query): Query<MasterQuery>,
    Path(video_id): Path<String>,
) -> Result<Response, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let id = video_id
        .strip_suffix(".m3u8")
        .ok_or_else(|| ApiError::invalid_request("missing .m3u8 suffix"))?;
    let video_id =
        VideoId::try_new(id).map_err(|_| ApiError::invalid_request("invalid video ID"))?;
    let streams = Box::pin(state.extractor.streams(&video_id))
        .await
        .map_err(|error| ApiError::from(error).with_reason_status())?;
    let streams = proxy_streams(
        streams,
        &state.public_url_proxy_base,
        state.hash_secret.as_deref(),
    );
    if streams.livestream {
        let location = streams
            .hls
            .ok_or_else(|| ApiError::unavailable("no live HLS playlist"))?;
        return Ok(live_redirect(location));
    }
    let body = build_master(&streams, id, &state.public_url, query.max_height)
        .ok_or_else(|| ApiError::not_found("no H.264 variant for this video"))?;
    Ok(playlist_response(body))
}

/// The GET /x/hls/{videoId}/{itag}.m3u8 handler: the byte-range media
/// playlist of one H.264 variant or one AAC audio rendition, built from its
/// fMP4 `sidx`.
pub async fn hls_media<E>(
    State(state): State<ApiState<E>>,
    Path((video_id, itag)): Path<(String, String)>,
) -> Result<Response, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let video_id =
        VideoId::try_new(&video_id).map_err(|_| ApiError::invalid_request("invalid video ID"))?;
    let itag = itag
        .strip_suffix(".m3u8")
        .ok_or_else(|| ApiError::invalid_request("missing .m3u8 suffix"))?
        .parse::<i32>()
        .map_err(|_| ApiError::invalid_request("invalid itag"))?;
    let streams = Box::pin(state.extractor.streams(&video_id))
        .await
        .map_err(|error| ApiError::from(error).with_reason_status())?;
    if streams.livestream {
        return Err(ApiError::not_found("this video is live"));
    }
    let stream = streams
        .video_streams
        .iter()
        .find(|stream| stream.itag == itag)
        .or_else(|| {
            streams
                .audio_streams
                .iter()
                .find(|stream| stream.itag == itag && is_aac(stream.codec.as_deref()))
        })
        .ok_or_else(|| ApiError::not_found("no such variant"))?
        .clone();
    let sidx = sidx_for(&stream).await?;
    let proxied = proxy_streams(
        streams,
        &state.public_url_proxy_base,
        state.hash_secret.as_deref(),
    );
    let media_url = proxied
        .video_streams
        .iter()
        .find(|stream| stream.itag == itag)
        .or_else(|| {
            proxied
                .audio_streams
                .iter()
                .find(|stream| stream.itag == itag && is_aac(stream.codec.as_deref()))
        })
        .and_then(|stream| stream.url.clone())
        .unwrap_or_default();
    Ok(playlist_response(build_media(&stream, &sidx, &media_url)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The index fetch goes only to YouTube's hosts over https (security
    /// review 12-27: the stream URL comes from YouTube's answer).
    #[test]
    fn only_allowed_upstream_hosts_are_fetched() {
        let allowed = proxy::ProxyConfig::default().allowed_domains;
        assert!(upstream_allowed(
            "https://rr1---sn-abc.googlevideo.com/videoplayback?itag=140",
            &allowed
        ));
        for bad in [
            "http://rr1---sn-abc.googlevideo.com/videoplayback",
            "https://example.org/videoplayback",
            "https://googlevideo.com.example.org/x",
            "not a url",
        ] {
            assert!(!upstream_allowed(bad, &allowed), "{bad} is refused");
        }
    }
    use model::streams::Streams;

    fn video(
        itag: i32,
        codec: &str,
        width: i32,
        height: i32,
        fps: i32,
        bitrate: i32,
    ) -> PipedStream {
        PipedStream {
            url: Some(format!("https://www.youtube.com/videoplayback?itag={itag}")),
            codec: Some(codec.to_string()),
            video_only: true,
            itag,
            bitrate,
            init_start: 0,
            init_end: 999,
            index_start: 1000,
            index_end: 2000,
            width,
            height,
            fps,
            ..Default::default()
        }
    }

    fn audio(itag: i32, codec: &str, bitrate: i32) -> PipedStream {
        PipedStream {
            url: Some(format!("https://www.youtube.com/videoplayback?itag={itag}")),
            codec: Some(codec.to_string()),
            video_only: false,
            itag,
            bitrate,
            init_start: 0,
            init_end: 99,
            index_start: 100,
            index_end: 200,
            ..Default::default()
        }
    }

    fn streams(video_streams: Vec<PipedStream>, audio_streams: Vec<PipedStream>) -> Streams {
        Streams {
            video_streams,
            audio_streams,
            ..Default::default()
        }
    }

    fn master(streams: Streams) -> String {
        build_master(&streams, "abc123", "http://localhost", None).expect("has a master")
    }

    #[test]
    fn master_lists_h264_variants_with_audio_group() {
        let body = master(streams(
            vec![
                video(137, "avc1.640028", 1280, 720, 30, 2_500_000),
                video(136, "avc1.4d401e", 640, 360, 30, 500_000),
            ],
            vec![audio(140, "mp4a.40.2", 128_000)],
        ));
        assert_eq!(body.matches("#EXT-X-STREAM-INF:").count(), 2);
        // The highest-bitrate variant comes first (720p).
        assert!(body.contains("RESOLUTION=1280x720"));
        assert!(body.contains("CODECS=\"avc1.640028,mp4a.40.2\""));
        assert!(body.contains("FRAME-RATE=30"));
        assert!(body.contains("BANDWIDTH=2628000"));
        assert!(body.contains("#EXT-X-MEDIA:TYPE=AUDIO"));
        assert!(body.contains("GROUP-ID=\"main\""));
        assert!(body.contains("DEFAULT=YES"));
        assert!(body.contains("AUTOSELECT=YES"));
        assert!(body.contains("AUDIO=\"main\""));
        assert!(body.contains("http://localhost/x/hls/abc123/137.m3u8"));
        // The audio rendition points at its own media playlist, not the
        // raw upstream URL.
        assert!(body.contains("AUTOSELECT=YES,URI=\"http://localhost/x/hls/abc123/140.m3u8\""));
    }

    #[test]
    fn master_drops_variants_taller_than_max_height() {
        let all = streams(
            vec![
                video(137, "avc1.640028", 1280, 720, 30, 2_500_000),
                video(136, "avc1.4d401e", 640, 360, 30, 500_000),
            ],
            vec![audio(140, "mp4a.40.2", 128_000)],
        );
        let dropped =
            build_master(&all, "abc123", "http://localhost", Some(360)).expect("has a master");
        assert!(dropped.contains("136.m3u8"));
        assert!(!dropped.contains("137.m3u8"));

        // No variant survives a too-small max height: no master.
        assert!(build_master(&all, "abc123", "http://localhost", Some(100)).is_none());
    }

    #[test]
    fn master_without_h264_is_none() {
        let streams = streams(
            vec![
                video(160, "vp09.00.10.08", 1920, 1080, 60, 3_000_000),
                video(22, "mp4v.20.9", 320, 240, 30, 250_000),
            ],
            vec![audio(140, "mp4a.40.2", 128_000)],
        );
        assert!(build_master(&streams, "abc123", "http://localhost", None).is_none());
    }

    #[test]
    fn media_playlist_lists_byte_ranges_and_durations() {
        let stream = video(137, "avc1.640028", 1280, 720, 30, 2_500_000);
        let sidx = sidx::parse(&build_test_sidx(
            &[(5000, 1000), (5000, 1000), (2500, 500)],
            0,
            1000,
        ))
        .expect("parses");
        // The stream's index range ends at 2000, so the first segment
        // starts at 2001.
        let body = build_media(&stream, &sidx, "http://localhost/proxy/video");
        assert!(body.contains("#EXT-X-VERSION:7"));
        assert!(body.contains("#EXT-X-PLAYLIST-TYPE:VOD"));
        assert!(body.contains("#EXT-X-TARGETDURATION:5"));
        assert!(body.contains("#EXT-X-MAP:URI=\"http://localhost/proxy/video\",BYTERANGE=1000@0"));
        assert!(body.contains("#EXTINF:5.000,\n#EXT-X-BYTERANGE:1000@2001"));
        assert!(body.contains("#EXTINF:2.500,\n#EXT-X-BYTERANGE:500@4001"));
        assert!(body.contains("#EXT-X-ENDLIST"));
    }

    #[test]
    fn media_playlist_counts_first_offset_once() {
        let stream = video(137, "avc1.640028", 1280, 720, 30, 2_500_000);
        let sidx = sidx::parse(&build_test_sidx(&[(5000, 1000), (5000, 1000)], 100, 1000))
            .expect("parses");
        // The box's first offset of 100 is relative to the first byte after
        // the index range (2001); the media playlist must not add it twice.
        let body = build_media(&stream, &sidx, "http://localhost/proxy/video");
        assert!(body.contains("#EXTINF:5.000,\n#EXT-X-BYTERANGE:1000@2101"));
        assert!(body.contains("#EXTINF:5.000,\n#EXT-X-BYTERANGE:1000@3101"));
    }

    /// A version 0 `sidx` with the given `first_offset`; each entry is
    /// `(duration, size)` and offsets accumulate from the first entry.
    fn build_test_sidx(entries: &[(u32, u32)], first_offset: u32, timescale: u32) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(&0u32.to_be_bytes());
        v.extend_from_slice(b"sidx");
        v.extend_from_slice(&0u32.to_be_bytes()); // version 0, flags 0
        v.extend_from_slice(&0u32.to_be_bytes()); // reference_ID
        v.extend_from_slice(&timescale.to_be_bytes());
        v.extend_from_slice(&0u32.to_be_bytes()); // earliest_presentation_time
        v.extend_from_slice(&first_offset.to_be_bytes());
        v.extend_from_slice(&0u16.to_be_bytes()); // reserved
        v.extend_from_slice(&(entries.len() as u16).to_be_bytes());
        for (dur, size) in entries {
            v.extend_from_slice(&(*size).to_be_bytes());
            v.extend_from_slice(&dur.to_be_bytes());
            v.extend_from_slice(&0u32.to_be_bytes()); // SAP info
        }
        let size = v.len() as u32;
        v[0..4].copy_from_slice(&size.to_be_bytes());
        v
    }
}
