//! Audio download (Phase 7.5): `GET /x/download/{videoId}/audio?itag=` sends
//! one audio-only stream of a video as a file (no muxing, no re-encoding).
//! The bytes come from the upstream URL in ranged pieces, the way the
//! player reads them, so long files are not throttled; a `Range` request
//! resumes a download. A few downloads run at once at most, one per client
//! address, and a client that stops reading loses its download
//! (`crate::download_pump`).

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use extractor::Extractor;
use futures_util::Stream;
use model::streams::PipedStream;
use model::video_id::VideoId;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use crate::api_error::ApiError;
use crate::client_addr::PeerAddr;
use crate::client_slots::{ClientSlot, ClientSlots};
use crate::config::ApiState;
use crate::download_pump::{STALL_TIMEOUT, pump};

/// The upstream piece size: the player's own reads are this order of size,
/// and larger single reads are throttled.
const CHUNK_BYTES: u64 = 10 * 1024 * 1024;
/// How long the upstream may take to answer or to send more. Time spent
/// waiting for a slow client does not count.
const UPSTREAM_TIMEOUT: Duration = Duration::from_secs(60);
/// Downloads running at once on this server; more get a retryable 503.
const MAX_CONCURRENT_DOWNLOADS: usize = 4;
/// The `Retry-After` of a client address that already runs a download.
const CLIENT_BUSY_RETRY_AFTER_SECS: u64 = 30;
/// The longest file name stem (before the extension), in characters.
const MAX_STEM_CHARS: usize = 120;

/// Whether the stream has a known size and an upstream URL.
pub(crate) fn has_bytes(stream: &PipedStream) -> bool {
    stream.content_length > 0 && stream.url.as_deref().is_some_and(|url| !url.is_empty())
}

/// The audio stream to send: `itag` when given (and an audio stream with a
/// known size and an upstream URL), else the original-language track's
/// best AAC (`audio/mp4`, the widest supported), else its best stream.
#[must_use]
pub fn choose_audio(streams: &[PipedStream], itag: Option<i32>) -> Option<&PipedStream> {
    let usable = |stream: &&PipedStream| has_bytes(stream);
    if let Some(itag) = itag {
        return streams
            .iter()
            .filter(usable)
            .find(|stream| stream.itag == itag);
    }
    let original = |stream: &&PipedStream| {
        stream
            .audio_track_type
            .as_deref()
            .is_none_or(|kind| kind.eq_ignore_ascii_case("original"))
    };
    let mp4 = |stream: &&PipedStream| {
        stream
            .mime_type
            .as_deref()
            .is_some_and(|mime| mime.starts_with("audio/mp4"))
    };
    let best = |pick: &dyn Fn(&&PipedStream) -> bool| {
        streams
            .iter()
            .filter(usable)
            .filter(|stream| pick(stream))
            .max_by_key(|stream| stream.bitrate)
    };
    best(&|s| original(s) && mp4(s))
        .or_else(|| best(&|s| original(s)))
        .or_else(|| best(&|_| true))
}

/// The file extension of an audio MIME type.
#[must_use]
pub fn audio_extension(mime: &str) -> &'static str {
    let essence = mime.split(';').next().unwrap_or("").trim();
    match essence {
        "audio/mp4" => "m4a",
        "audio/webm" => "webm",
        _ => "audio",
    }
}

/// A file name stem from a title: path and reserved characters and control
/// characters become `_`, whitespace (newlines too) collapses to one space, at most
/// [`MAX_STEM_CHARS`] characters; `audio` when nothing is left.
#[must_use]
pub fn file_stem(title: &str) -> String {
    let cleaned: String = title
        .chars()
        .map(|c| {
            if c.is_whitespace() {
                ' '
            } else if c.is_control()
                || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
            {
                '_'
            } else {
                c
            }
        })
        .collect();
    let collapsed = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed: String = collapsed
        .trim_matches(|c: char| c == '.' || c == ' ')
        .chars()
        .take(MAX_STEM_CHARS)
        .collect();
    if trimmed.is_empty() {
        "audio".to_owned()
    } else {
        trimmed
    }
}

/// The `Content-Disposition` value: an ASCII fallback name plus the UTF-8
/// name (RFC 6266 / 5987).
#[must_use]
pub fn content_disposition(stem: &str, extension: &str) -> String {
    let ascii: String = stem
        .chars()
        .map(|c| if c.is_ascii() && c != '%' { c } else { '_' })
        .collect();
    let mut encoded = String::new();
    for byte in format!("{stem}.{extension}").bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(char::from(byte));
            }
            other => encoded.push_str(&format!("%{other:02X}")),
        }
    }
    format!("attachment; filename=\"{ascii}.{extension}\"; filename*=UTF-8''{encoded}")
}

/// A `Range` this route cannot serve (answered 416).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnsatisfiableRange;

/// The byte range a `Range` header asks for, inclusive, within a file of
/// `length` bytes: `bytes=N-` or `bytes=N-M` (one range only). `None` for
/// no header.
///
/// # Errors
/// [`UnsatisfiableRange`] for any other form, or a range outside the file.
pub fn requested_range(
    header: Option<&str>,
    length: u64,
) -> Result<Option<(u64, u64)>, UnsatisfiableRange> {
    let Some(value) = header else {
        return Ok(None);
    };
    let spec = value
        .trim()
        .strip_prefix("bytes=")
        .ok_or(UnsatisfiableRange)?;
    if spec.contains(',') {
        return Err(UnsatisfiableRange);
    }
    let (start, end) = spec.split_once('-').ok_or(UnsatisfiableRange)?;
    let start: u64 = start.trim().parse().map_err(|_| UnsatisfiableRange)?;
    let last = length.saturating_sub(1);
    let end: u64 = match end.trim() {
        "" => last,
        end => end
            .parse::<u64>()
            .map_err(|_| UnsatisfiableRange)?
            .min(last),
    };
    if start >= length || end < start {
        return Err(UnsatisfiableRange);
    }
    Ok(Some((start, end)))
}

/// The upstream pieces covering `start..=end`, each at most `size` bytes.
#[must_use]
pub fn chunk_ranges(start: u64, end: u64, size: u64) -> Vec<(u64, u64)> {
    let mut pieces = Vec::new();
    let mut from = start;
    while from <= end {
        let to = from.saturating_add(size - 1).min(end);
        pieces.push((from, to));
        from = to + 1;
    }
    pieces
}

fn permits() -> &'static Arc<Semaphore> {
    static PERMITS: OnceLock<Arc<Semaphore>> = OnceLock::new();
    PERMITS.get_or_init(|| Arc::new(Semaphore::new(MAX_CONCURRENT_DOWNLOADS)))
}

fn http() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| proxy::client(&["googlevideo.com".to_owned()]))
}

/// Whether `url` is an https URL on a googlevideo host. The host is the
/// one the HTTP client will connect to (parsed, so a `\` or `@` in the
/// authority cannot hide another host behind a googlevideo suffix).
fn upstream_ok(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|parsed| {
        parsed.scheme() == "https"
            && parsed
                .host_str()
                .is_some_and(|host| host.ends_with(".googlevideo.com"))
    })
}

/// The URL of one upstream piece (the `range` query parameter, like the
/// player's own requests).
fn piece_url(url: &str, (from, to): (u64, u64)) -> String {
    let separator = if url.contains('?') { '&' } else { '?' };
    format!("{url}{separator}range={from}-{to}")
}

/// The next bytes of an upstream piece; `None` at its end.
async fn next_bytes(response: &mut reqwest::Response) -> Result<Option<Bytes>, ()> {
    tokio::time::timeout(UPSTREAM_TIMEOUT, response.chunk())
        .await
        .map_err(|_elapsed| ())?
        .map_err(|_error| ())
}

/// The slots one running download holds: one of the server's download
/// permits and its client address's slot. Both go back when the download
/// ends, fails, is dropped or stalls.
struct DownloadSlots {
    _permit: OwnedSemaphorePermit,
    _client: ClientSlot,
}

/// The file's bytes: the pieces fetched one after another. An upstream
/// failure ends the stream with an error, so the client sees a short
/// (failed) download rather than a corrupt one.
fn pieces_of(
    url: String,
    pieces: Vec<(u64, u64)>,
) -> impl Stream<Item = Result<Bytes, std::io::Error>> + Send + 'static {
    type Piece = Option<reqwest::Response>;
    let state: (String, std::vec::IntoIter<(u64, u64)>, Piece) = (url, pieces.into_iter(), None);
    futures_util::stream::unfold(state, |(url, mut pieces, current)| async move {
        let failed = |url| {
            // Nothing follows a failure: the body ends short.
            Some((
                Err(std::io::Error::other("upstream read failed")),
                (url, Vec::new().into_iter(), None),
            ))
        };
        if let Some(mut response) = current {
            match next_bytes(&mut response).await {
                Ok(Some(bytes)) => {
                    return Some((
                        Ok::<Bytes, std::io::Error>(bytes),
                        (url, pieces, Some(response)),
                    ));
                }
                Ok(None) => {}
                Err(_) => return failed(url),
            }
        }
        loop {
            let piece = pieces.next()?;
            let request = http().get(piece_url(&url, piece)).send();
            let response = tokio::time::timeout(UPSTREAM_TIMEOUT, request)
                .await
                .ok()
                .and_then(Result::ok)
                .filter(|response| response.status().is_success());
            let Some(mut response) = response else {
                return failed(url);
            };
            match next_bytes(&mut response).await {
                Ok(Some(bytes)) => {
                    return Some((Ok(bytes), (url, pieces, Some(response))));
                }
                // An empty piece: go on with the next one.
                Ok(None) => {}
                Err(_) => return failed(url),
            }
        }
    })
}

/// The download key of the request's client: its resolved address (an
/// IPv6 client as its /64), like the login limits count it.
pub(crate) fn download_client<E>(
    state: &ApiState<E>,
    headers: &HeaderMap,
    peer: PeerAddr,
) -> String {
    crate::login_limit::addr_key(
        crate::client_addr::resolve(peer.0, headers, state.limits.trust_forwarded_for()).client,
    )
}

/// `GET /x/download/{videoId}/audio?itag=<n>`: one audio stream as a file
/// download (`Content-Disposition: attachment`, the video title as the
/// name). 400 bad id, 404 no such audio stream, 416 bad range, 429 when
/// the client address already runs a download, 503 when the server's
/// download slots are taken; video errors map like `/streams`.
pub(crate) async fn audio_download<E>(
    State(state): State<ApiState<E>>,
    peer: PeerAddr,
    Path(video_id): Path<String>,
    Query(query): Query<std::collections::HashMap<String, String>>,
    headers: HeaderMap,
) -> Result<Response, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let id =
        VideoId::try_new(&video_id).map_err(|_| ApiError::invalid_request("invalid video id"))?;
    let itag = match query.get("itag") {
        Some(raw) => Some(
            raw.parse::<i32>()
                .map_err(|_| ApiError::invalid_request("invalid itag"))?,
        ),
        None => None,
    };
    let streams = state.extractor.streams(&id).await?;
    if streams.livestream {
        return Err(ApiError::invalid_request(
            "live streams cannot be downloaded",
        ));
    }
    let stream = choose_audio(&streams.audio_streams, itag)
        .ok_or_else(|| ApiError::not_found("no downloadable audio stream"))?;
    let extension = audio_extension(stream.mime_type.as_deref().unwrap_or(""));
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

/// The answer that sends `stream` as a file named after `title`, or the
/// part of it that the request's `Range` asks for, counted against the
/// `client` key of `downloads`.
pub(crate) fn send_file(
    stream: &PipedStream,
    title: Option<&str>,
    extension: &str,
    headers: &HeaderMap,
    downloads: &ClientSlots,
    client: &str,
) -> Result<Response, ApiError> {
    let url = stream.url.clone().unwrap_or_default();
    if !upstream_ok(&url) {
        return Err(ApiError::not_found("no downloadable stream"));
    }
    let length = u64::try_from(stream.content_length).unwrap_or(0);
    let range_header = headers
        .get(header::RANGE)
        .and_then(|value| value.to_str().ok());
    let Ok(range) = requested_range(range_header, length) else {
        let mut response = StatusCode::RANGE_NOT_SATISFIABLE.into_response();
        if let Ok(value) = HeaderValue::from_str(&format!("bytes */{length}")) {
            response.headers_mut().insert(header::CONTENT_RANGE, value);
        }
        return Ok(response);
    };
    let Some(client_slot) = downloads.try_acquire(client) else {
        return Ok(ApiError::too_many_requests(CLIENT_BUSY_RETRY_AFTER_SECS));
    };
    let permit = Arc::clone(permits()).try_acquire_owned().map_err(|_| {
        ApiError::service_unavailable("too many downloads right now, try again soon")
    })?;
    let slots = DownloadSlots {
        _permit: permit,
        _client: client_slot,
    };
    let (start, end) = range.unwrap_or((0, length.saturating_sub(1)));
    let mime = stream.mime_type.clone().unwrap_or_default();
    let essence = mime.split(';').next().unwrap_or("").trim().to_owned();
    let stem = file_stem(title.unwrap_or(""));
    let body = pump(
        pieces_of(url, chunk_ranges(start, end, CHUNK_BYTES)),
        slots,
        STALL_TIMEOUT,
    );
    let mut response = body.into_response();
    *response.status_mut() = if range.is_some() {
        StatusCode::PARTIAL_CONTENT
    } else {
        StatusCode::OK
    };
    let out = response.headers_mut();
    let content_type = if essence.starts_with("audio/") || essence.starts_with("video/") {
        essence
    } else {
        "application/octet-stream".to_owned()
    };
    if let Ok(value) = HeaderValue::from_str(&content_type) {
        out.insert(header::CONTENT_TYPE, value);
    }
    out.insert(header::CONTENT_LENGTH, HeaderValue::from(end - start + 1));
    out.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    out.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    if let Ok(value) = HeaderValue::from_str(&content_disposition(&stem, extension)) {
        out.insert(header::CONTENT_DISPOSITION, value);
    }
    if range.is_some()
        && let Ok(value) = HeaderValue::from_str(&format!("bytes {start}-{end}/{length}"))
    {
        out.insert(header::CONTENT_RANGE, value);
    }
    Ok(response)
}

#[cfg(test)]
#[path = "audio_download_tests.rs"]
mod tests;
