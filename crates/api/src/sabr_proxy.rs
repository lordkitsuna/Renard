//! The `/proxy/sabr/...` segment routes (yt-sabr-3b): they serve init
//! segments and media segments of a live SABR stream to a plain HTTP
//! player. The client only ever sees these signed, expiring URLs; the
//! SABR session itself (its URL, config and cookies) stays in-process.
//!
//! A URL is `{proxy base}/sabr/{sid}/{format}/{init|<sequence>}?expire=…`
//! plus, when a hash secret is configured, `qhash=…` — the same signing
//! recipe every other proxy URL uses (see [`proxy::query_hash`]), taken
//! over the full public path. The sid is a random, unguessable id bound
//! to one (owner, video) stream: the handler re-derives the caller's
//! owner bucket and 404s on any mismatch, so one caller can never read
//! another's stream.

use std::net::IpAddr;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::Json;
use axum::body::Body;
use axum::extract::OriginalUri;
use axum::extract::Path;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::http::HeaderValue;
use axum::http::Method;
use axum::http::StatusCode;
use axum::http::header;
use axum::response::IntoResponse;
use axum::response::Response;

use bytes::Bytes;
use sabr::FormatId;
use sabr::FormatKey;
use sabr::StreamError;

use crate::api_error::ApiError;
use extractor::Extractor;

use crate::client_addr::{Peer, PeerAddr, resolve};
use crate::config::ApiState;
use crate::sabr_serve::SabrSegmentSource;

/// The validity window we hand out for one SABR segment URL. A manifest
/// signs all of its URLs at once, so this must cover watching the whole
/// video; the sid itself expires with the stream, usually far earlier.
pub const SABR_URL_TTL_SECS: u64 = 12 * 3600;

/// Hard ceiling for one segment request, so a wedged stream cannot hold
/// the task forever (the stream layer's own `request_wait` is shorter).
pub const SABR_HANDLER_TIMEOUT: Duration = Duration::from_secs(20);

/// `Retry-After` we advise when the stream table is full.
pub const SABR_TABLE_RETRY_AFTER_SECS: u64 = 5;

/// The init-segment URL tail, the counterpart of `{sequence}`. Also the
/// `media` argument the manifest builder passes for init URLs.
pub const INIT_SEGMENT_URL: &str = "init";

/// The proxy path these URLs live under, relative to the proxy base.
const SABR_REL_PREFIX: &str = "/sabr/";

/// The public path prefix the proxy is nested at (mirrors the server's
/// nest and `dash_manifest::is_proxy_url`'s `/proxy/` convention); the
/// signature covers the full public path.
const PUBLIC_PROXY_PREFIX: &str = "/proxy";

/// The proxy-relative path of one SABR segment: `init` or the decimal
/// sequence number as the last segment. The URLs themselves are written
/// by [`crate::sabr_url_signer::SabrUrlSigner`]; the tests spell the
/// shape with this.
#[cfg(test)]
pub fn sabr_media_path(sid: &str, itag: i32, last_modified: u64, media: &str) -> String {
    format!("{SABR_REL_PREFIX}{sid}/{itag}_{last_modified}/{media}")
}

/// The proxy-relative path every segment of stream `sid` starts with
/// (a segment path up to its format).
pub(crate) fn sabr_stream_path(sid: &str) -> String {
    format!("{SABR_REL_PREFIX}{sid}/")
}

/// The public counterpart of [`sabr_stream_path`].
pub(crate) fn sabr_public_stream_path(sid: &str) -> String {
    format!("{PUBLIC_PROXY_PREFIX}{SABR_REL_PREFIX}{sid}/")
}

/// The full public path of one SABR segment URL (what the signature and
/// the handler see); for the tests, like [`sabr_media_path`].
#[cfg(test)]
pub fn sabr_public_path(sid: &str, itag: i32, last_modified: u64, media: &str) -> String {
    format!(
        "{PUBLIC_PROXY_PREFIX}{}",
        sabr_media_path(sid, itag, last_modified, media)
    )
}

/// The full public URL of one SABR segment, signed (and time-limited)
/// exactly like the other proxy URLs: `expire` always, `qhash` when a
/// hash secret is configured.
pub fn signed_sabr_url(
    proxy_base: &str,
    sid: &str,
    itag: i32,
    last_modified: u64,
    media: &str,
    hash_secret: Option<&str>,
    now_secs: u64,
) -> String {
    let mut url = String::new();
    crate::sabr_url_signer::SabrUrlSigner::new(proxy_base, sid, hash_secret, now_secs).push_url(
        itag,
        last_modified,
        media,
        &mut url,
    );
    url
}

/// GET and HEAD `/proxy/sabr/{sid}/{format}/init`.
pub async fn sabr_init<E>(
    State(state): State<ApiState<E>>,
    uri: OriginalUri,
    method: Method,
    headers: HeaderMap,
    peer: PeerAddr,
    Path((sid, format)): Path<(String, String)>,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    let Some((itag, last_modified)) = parse_format(&format) else {
        return not_found();
    };
    let source = match verify_and_resolve(&state, &uri, &headers, peer.0, &sid).await {
        Ok(source) => source,
        Err(error) => return error.into_response(),
    };
    let format_id = FormatId {
        itag,
        last_modified,
        xtags: String::new(),
    };
    let bytes = match tokio::time::timeout(SABR_HANDLER_TIMEOUT, source.get_init(&format_id)).await
    {
        Ok(Ok(bytes)) => bytes,
        Ok(Err(error)) => return stream_error_response(&error),
        Err(_) => return gateway_timeout(),
    };
    let content_type = source_content_type(source.as_ref(), itag, last_modified);
    bytes_response(&method, StatusCode::OK, &bytes, &content_type)
}

/// GET and HEAD `/proxy/sabr/{sid}/{format}/{sequence}`.
pub async fn sabr_segment<E>(
    State(state): State<ApiState<E>>,
    uri: OriginalUri,
    method: Method,
    headers: HeaderMap,
    peer: PeerAddr,
    Path((sid, format, segment)): Path<(String, String, String)>,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    if segment == INIT_SEGMENT_URL {
        return sabr_init(
            State(state),
            uri,
            method,
            headers,
            peer,
            Path((sid, format)),
        )
        .await;
    }
    let Some((itag, last_modified)) = parse_format(&format) else {
        return not_found();
    };
    let Ok(sequence) = segment.parse::<i64>() else {
        return not_found();
    };
    let source = match verify_and_resolve(&state, &uri, &headers, peer.0, &sid).await {
        Ok(source) => source,
        Err(error) => return error.into_response(),
    };
    let format_id = FormatId {
        itag,
        last_modified,
        xtags: String::new(),
    };
    let bytes = match tokio::time::timeout(
        SABR_HANDLER_TIMEOUT,
        source.get_segment(&format_id, sequence),
    )
    .await
    {
        Ok(Ok(bytes)) => bytes,
        Ok(Err(error)) => return stream_error_response(&error),
        Err(_) => return gateway_timeout(),
    };
    let content_type = source_content_type(source.as_ref(), itag, last_modified);
    segment_bytes_response(&method, &headers, bytes, &content_type)
}

/// The shared front of both routes: expiry, signature, owner binding.
/// Returns the stream source for this caller, or the error to answer with.
async fn verify_and_resolve<E>(
    state: &ApiState<E>,
    uri: &axum::http::Uri,
    headers: &HeaderMap,
    peer: Peer,
    sid: &str,
) -> Result<Arc<dyn SabrSegmentSource>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let pairs: Vec<(String, String)> =
        url::form_urlencoded::parse(uri.query().unwrap_or_default().as_bytes())
            .map(|(key, value)| (key.into_owned(), value.into_owned()))
            .collect();
    verify_signed(
        uri.path(),
        &pairs,
        state.hash_secret.as_deref(),
        wall_now_secs(),
    )
    .map_err(|_| ApiError::invalid_request("this stream link is not valid"))?;
    let owner = owner_for(state, headers, peer).await;
    state
        .sabr
        .stream_for(sid, &owner)
        .ok_or_else(|| ApiError::not_found("stream not found"))
}

/// The wall clock in whole seconds since the epoch: what `expire`
/// values are compared against. A function so the manifest builder and
/// the route handlers sign and verify with the same reading.
pub fn wall_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

/// Checks the `expire` (always) and `qhash` (when a secret is configured)
/// parameters of a SABR URL, exactly like the other proxy routes.
pub fn verify_signed(
    path: &str,
    pairs: &[(String, String)],
    hash_secret: Option<&str>,
    now_secs: u64,
) -> Result<(), StatusCode> {
    let expire = pairs
        .iter()
        .find(|(key, _)| key == "expire")
        .map(|(_, value)| value.as_str());
    // A SABR URL must carry its own expiry (unlike an upstream
    // videoplayback URL, which inherits the upstream signature's): a
    // missing or unparseable `expire` is a bad link.
    let Some(expire) = expire else {
        return Err(StatusCode::BAD_REQUEST);
    };
    if proxy::is_expired(Some(expire), now_secs) {
        return Err(StatusCode::BAD_REQUEST);
    }
    if let Some(secret) = hash_secret {
        let given = pairs
            .iter()
            .find(|(key, _)| key == "qhash")
            .map(|(_, value)| value.as_str());
        let expected = proxy::query_hash(pairs, path, secret);
        if !proxy::qhash_matches(given, &expected) {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    Ok(())
}

/// The signed-in viewer of this request: a bearer session token, one of
/// the user's API keys (key-viewer: a key is that user, so another service
/// linked with it plays as them), or the web UI's `rp_session` cookie (the
/// browser player sends no bearer token).
pub(crate) async fn viewer_id<E>(state: &ApiState<E>, headers: &HeaderMap) -> Option<uuid::Uuid>
where
    E: Extractor + Send + Sync + 'static,
{
    if let Ok((user, _source)) = crate::accounts::authenticate(state, headers).await {
        return Some(user.id);
    }
    let token = crate::web_session::cookie_token(headers)?;
    let database = state.db.as_ref()?;
    let (user, _session) = crate::session_memo::session_user(database, &auth::hash_token(&token))
        .await
        .ok()??;
    Some(user.id)
}

/// The owner bucket for this request: `"u{id}"` for a signed-in viewer
/// (bearer token, API key or web session cookie), else `"anon-{network}"` — the
/// IPv4 /24 or IPv6 /64 of the resolved client address (never the full
/// address), or `"anon-unknown"`.
pub async fn owner_for<E>(state: &ApiState<E>, headers: &HeaderMap, peer: Peer) -> String
where
    E: Extractor + Send + Sync + 'static,
{
    match viewer_id(state, headers).await {
        Some(user) => format!("u{user}"),
        None => {
            let client = resolve(peer, headers, state.limits.trust_forwarded_for()).client;
            format!(
                "{}{}",
                crate::sabr_serve::ANON_OWNER_PREFIX,
                address_bucket(client)
            )
        }
    }
}

/// The address bucket: the IPv4 /24 or IPv6 /64 network, or `unknown`.
fn address_bucket(client: Option<IpAddr>) -> String {
    match client {
        Some(IpAddr::V4(v4)) => {
            let octets = v4.octets();
            format!("{}/{}/{}/24", octets[0], octets[1], octets[2])
        }
        Some(IpAddr::V6(v6)) => {
            let segments = v6.segments();
            format!(
                "{:x}:{:x}:{:x}:{:x}/64",
                segments[0], segments[1], segments[2], segments[3]
            )
        }
        None => "unknown".to_string(),
    }
}

/// Whether `format` names a usable format id (`{itag}_{last_modified}`).
fn parse_format(format: &str) -> Option<(i32, u64)> {
    let (itag, last_modified) = format.split_once('_')?;
    let itag = itag.parse::<i32>().ok()?;
    let last_modified = last_modified.parse::<u64>().ok()?;
    (itag > 0).then_some((itag, last_modified))
}

/// The format's mime type as the stream reported it, or the generic
/// binary type (SABR media parts are all ISO BMFF fragments). A reported
/// type that is no valid header value counts as none: the answer's
/// builder would otherwise fail on YouTube's text.
fn source_content_type(source: &dyn SabrSegmentSource, itag: i32, last_modified: u64) -> String {
    let key = FormatKey {
        itag,
        last_modified,
    };
    source
        .mime_type(&key)
        .filter(|mime| HeaderValue::from_str(mime).is_ok())
        .unwrap_or_else(|| "application/octet-stream".to_string())
}

/// A full (200) or partial (206) response for one in-memory segment.
fn segment_bytes_response(
    method: &Method,
    headers: &HeaderMap,
    bytes: Bytes,
    content_type: &str,
) -> Response {
    let total = bytes.len();
    let Some(range) = parse_range(headers.get(header::RANGE), total) else {
        return bytes_response(method, StatusCode::OK, &bytes, content_type);
    };
    let Some((start, end)) = range else {
        return unsatisfiable(total);
    };
    let slice = bytes.slice(start..end + 1);
    let mut response = bytes_response(method, StatusCode::PARTIAL_CONTENT, &slice, content_type);
    if let Ok(value) = HeaderValue::from_str(&format!("bytes {start}-{end}/{total}")) {
        response.headers_mut().insert(header::CONTENT_RANGE, value);
    }
    response
}

/// A 200/206 body response (HEAD: the same headers, empty body).
fn bytes_response(
    method: &Method,
    status: StatusCode,
    bytes: &Bytes,
    content_type: &str,
) -> Response {
    let body = if method == Method::HEAD {
        Body::empty()
    } else {
        Body::from(bytes.clone())
    };
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, content_type)
        .header(header::CACHE_CONTROL, "no-store")
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_LENGTH, bytes.len().to_string())
        .body(body)
        .expect("static headers and a bytes body always build")
}

/// Parses a `bytes=start-end` header (single range only): `None` for no
/// (or unparsable) Range header, `Some(None)` for an unsatisfiable one,
/// `Some((start, end))` — inclusive — otherwise.
fn parse_range(header: Option<&HeaderValue>, total: usize) -> Option<Option<(usize, usize)>> {
    let raw = header?.to_str().ok()?;
    let spec = raw.strip_prefix("bytes=")?;
    if spec.contains(',') {
        return Some(None);
    }
    let total_last = total.checked_sub(1)?;
    let (start, end) = spec.split_once('-')?;
    if start.is_empty() {
        // A suffix range: the last N bytes.
        let suffix = end.parse::<usize>().ok()?;
        if suffix == 0 {
            return Some(None);
        }
        return Some(Some((total.saturating_sub(suffix), total_last)));
    }
    let start = start.parse::<usize>().ok()?;
    let end = if end.is_empty() {
        total_last
    } else {
        end.parse::<usize>().ok()?
    };
    if start > end || start > total_last {
        return Some(None);
    }
    Some(Some((start, end.min(total_last))))
}

/// The 416 response for an unsatisfiable range.
fn unsatisfiable(total: usize) -> Response {
    Response::builder()
        .status(StatusCode::RANGE_NOT_SATISFIABLE)
        .header(header::CONTENT_RANGE, format!("bytes */{total}"))
        .header(header::CACHE_CONTROL, "no-store")
        .header(header::CONTENT_LENGTH, "0")
        .body(Body::empty())
        .expect("static headers and an empty body always build")
}

/// A log label for a stream failure: the variant (and the session
/// failure's variant) only, never upstream text, URLs or tokens.
fn stream_error_kind(error: &StreamError) -> &'static str {
    use sabr::SabrSessionError as Session;
    match error {
        StreamError::NotFound => "not_found",
        StreamError::Timeout => "timeout",
        StreamError::Protected { .. } => "protected",
        StreamError::InitUnavailable => "init_unavailable",
        StreamError::SessionFailed(session) => match session {
            Session::InvalidInput(_) => "session:invalid_input",
            Session::WrongContentType(_) => "session:wrong_content_type",
            Session::Transport(_) => "session:transport",
            Session::Parse(_) => "session:parse",
            Session::Protection { .. } => "session:protection",
            Session::Server { .. } => "session:server",
            Session::RedirectLoop => "session:redirect_loop",
            Session::Stalled => "session:stalled",
            Session::SegmentTooLarge => "session:segment_too_large",
            Session::ReloadRequired => "session:reload_required",
        },
    }
}

/// The transport tags whose text after `tag: ` is Renard's own fixed words
/// (a status code, a timeout), safe for a log line.
const TRANSPORT_TAGS_WITH_OWN_TEXT: [&str; 3] = ["http-status", "read-timeout", "host"];
/// The transport tags whose text comes from reqwest: the sabr crate strips
/// the request URL from it (sec-sabr), and only the tag is logged anyway,
/// so a future reqwest text change cannot leak YouTube's signed query.
const TRANSPORT_TAGS_TAG_ONLY: [&str; 3] = ["client", "request", "body"];

/// Why a stream ended, for its one log line (sabr-end-log): the kind
/// label plus the safe detail of that kind. `None` for an error that does
/// not end the stream (a missing segment, a slow one). Never upstream
/// text that could carry a URL, a token or a cookie.
pub(crate) fn stream_end_detail(error: &StreamError) -> Option<String> {
    use sabr::SabrSessionError as Session;
    let kind = stream_error_kind(error);
    let detail = match error {
        StreamError::NotFound | StreamError::Timeout | StreamError::InitUnavailable => {
            return None;
        }
        StreamError::Protected { status, .. } => format!("{kind}, status {status}"),
        StreamError::SessionFailed(Session::Transport(message)) => {
            let (tag, text) = message.split_once(": ").unwrap_or((message.as_str(), ""));
            if TRANSPORT_TAGS_WITH_OWN_TEXT.contains(&tag) {
                format!("{kind}, {tag}: {text}")
            } else if TRANSPORT_TAGS_TAG_ONLY.contains(&tag) {
                format!("{kind}, {tag}")
            } else {
                kind.to_owned()
            }
        }
        StreamError::SessionFailed(Session::Server { error_type, code }) => {
            format!("{kind}, {} {code}", wire_tag(error_type))
        }
        StreamError::SessionFailed(Session::Protection { status, .. }) => {
            format!("{kind}, status {status}")
        }
        StreamError::SessionFailed(_) => kind.to_owned(),
    };
    Some(detail)
}

/// A wire tag cut to a short, plain token (letters, digits, `_`, `.`, `-`).
fn wire_tag(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
        .take(40)
        .collect()
}

/// Maps one typed [`StreamError`] to a status; the message never carries
/// session details, only the shape of the failure.
fn stream_error_response(error: &StreamError) -> Response {
    match error {
        StreamError::NotFound => not_found(),
        StreamError::Timeout => gateway_timeout(),
        // The kind label only (never the session error's own text, which
        // may carry upstream detail): enough to tell failures apart.
        StreamError::SessionFailed(_) | StreamError::Protected { .. } => error_body(
            StatusCode::BAD_GATEWAY,
            &format!(
                "the SABR session serving this stream failed ({})",
                stream_error_kind(error)
            ),
        ),
        StreamError::InitUnavailable => error_body(
            StatusCode::BAD_GATEWAY,
            "the server never sent this format's init segment",
        ),
    }
}

/// The 404 body: an unknown sid, an expired stream, a wrong owner or a
/// segment outside the stream — deliberately all the same answer.
fn not_found() -> Response {
    error_body(StatusCode::NOT_FOUND, "this stream link is no longer valid")
}

/// The 504 body for a segment the upstream never delivered in time.
fn gateway_timeout() -> Response {
    error_body(
        StatusCode::GATEWAY_TIMEOUT,
        "the segment did not arrive in time; retry it",
    )
}

/// One JSON error body with `no-store`. Bodies never carry the sid, the
/// signature or any session detail.
fn error_body(status: StatusCode, message: &str) -> Response {
    (
        status,
        [(header::CACHE_CONTROL, "no-store")],
        Json(serde_json::json!({ "error": status.as_str(), "message": message })),
    )
        .into_response()
}

/// The 503 response for a full stream table, with `Retry-After` advice.
#[must_use]
pub fn table_full_response() -> Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        [(header::RETRY_AFTER, SABR_TABLE_RETRY_AFTER_SECS.to_string())],
        Json(serde_json::json!({
            "error": "unavailable",
            "message": "too many streams are open right now; retry shortly",
        })),
    )
        .into_response()
}

/// Maps a full-table error from the open path to its response (used by
/// the manifest handler, where the table can refuse a new stream).
pub fn serve_full_response(error: &crate::sabr_serve::SabrServeError) -> Option<Response> {
    match error {
        crate::sabr_serve::SabrServeError::TableFull
        | crate::sabr_serve::SabrServeError::UserFull => Some(table_full_response()),
        crate::sabr_serve::SabrServeError::Unavailable => None,
    }
}

#[cfg(test)]
#[path = "sabr_proxy_tests.rs"]
mod tests;
