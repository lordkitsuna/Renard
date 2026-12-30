//! The `GET /videoplayback` passthrough handler and the proxy router.

use std::time::{SystemTime, UNIX_EPOCH};

use axum::Router;
use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;

use crate::byte_range::ByteRange;
use crate::cors::cors_headers;
use crate::expiry::is_expired;
use crate::host_match::is_host_under;
use crate::image_proxy::image_proxy;
use crate::manifest_proxy::manifest_proxy;
use crate::proxy_config::ProxyConfig;
use crate::proxy_error::ProxyError;
use crate::query_pairs::query_pairs;
use crate::response_headers::response_headers;
use crate::twitch_media::twitch_media;
use crate::twitch_vod_media::twitch_vod_media;
use crate::upstream_url::upstream_url;
use crate::video_playback_post::video_playback_post;

/// The path the proxy serves.
const PATH: &str = "/videoplayback";
/// User agent sent upstream for regular requests.
pub(crate) const USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; rv:102.0) Gecko/20100101 Firefox/102.0";
/// User agent sent upstream when the client requested the Android client.
const ANDROID_USER_AGENT: &str = "com.google.android.youtube/1537338816 (Linux; U; Android 13; en_US; ; Build/TQ2A.230505.002; Cronet/113.0.5672.24)";

/// State shared by the proxy handlers.
#[derive(Clone)]
pub struct ProxyState {
    pub client: reqwest::Client,
    pub config: ProxyConfig,
    /// The popular-image cache (owner 12-14); `None` disables it.
    pub image_cache: Option<std::sync::Arc<crate::image_cache::ImageCache>>,
}

/// The axum router of the proxy.
pub fn router(state: ProxyState) -> Router {
    let router = Router::new()
        .route(
            PATH,
            get(video_playback)
                .post(video_playback_post)
                .options(preflight),
        )
        // Path-style segment URLs from rewritten manifests, e.g.
        // `/videoplayback/id/.../file/seg.ts`.
        .route(
            "/videoplayback/{*rest}",
            get(video_playback)
                .post(video_playback_post)
                .options(preflight),
        )
        // Manifests are rewritten, images are passed through: the manifest
        // route must come before the catch-all.
        .route(
            "/api/manifest/{*rest}",
            get(manifest_proxy).options(preflight),
        )
        // YouTube captions (subtitle URLs of /streams).
        .route(
            crate::captions_proxy::CAPTIONS_PATH,
            get(crate::captions_proxy::captions_proxy).options(preflight),
        )
        // Twitch media (segments, init maps, parts) with the upstream path
        // carried after the /twitch prefix.
        .route("/twitch/{*rest}", get(twitch_media).options(preflight))
        // Twitch VOD media (segments, playlists) from rotating CloudFront
        // hosts, guarded by signature, host suffix and media suffix checks.
        .route(
            "/twitchvod/{*rest}",
            get(twitch_vod_media).options(preflight),
        );
    // Catch-all: every other path goes to the image handler, which rejects
    // non-image hosts with a 400.
    router
        .route("/{*rest}", get(image_proxy).options(preflight))
        .layer(axum::middleware::map_response(harden))
        .with_state(state)
}

/// Every proxy response is served from Renard's own origin, so none may
/// act as a page there: no content sniffing, and a sandboxing CSP in case
/// an allowed upstream ever answers with HTML.
async fn harden(mut response: Response) -> Response {
    let headers = response.headers_mut();
    headers.insert(
        axum::http::header::X_CONTENT_TYPE_OPTIONS,
        axum::http::HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        axum::http::header::CONTENT_SECURITY_POLICY,
        axum::http::HeaderValue::from_static("sandbox; default-src 'none'"),
    );
    response
}

/// The CORS preflight response.
async fn preflight() -> Response {
    let mut response = StatusCode::OK.into_response();
    *response.headers_mut() = cors_headers();
    response
}

/// Fetches a video from the `host` query parameter and streams it back,
/// translating a client `Range` header into a `range` query parameter.
pub async fn video_playback(
    State(state): State<ProxyState>,
    request: Request,
) -> Result<Response, ProxyError> {
    let path = request.uri().path();
    let query = request.uri().query().unwrap_or("");
    let mut pairs = query_pairs(query);
    let content_length = pairs
        .iter()
        .find_map(|(key, value)| (key == "clen").then(|| value.parse::<u64>().ok()).flatten());
    let range_header = request.headers().get(header::RANGE);
    let client_range = range_header
        .map(|value| {
            let text = value
                .to_str()
                .map_err(|_| ProxyError::BadRange("non-UTF-8 range header".to_string()))?;
            ByteRange::resolve(text, content_length)
        })
        .transpose()?
        .flatten();
    // A suffix range with no known length resolves to nothing: the header
    // then goes upstream as it is.
    let mut forward_range_header = range_header.is_some() && client_range.is_none();
    if !pairs.iter().any(|(key, _)| key == "range")
        && let Some(range) = client_range
    {
        match range.to_query_value(content_length) {
            Some(value) => pairs.push(("range".to_string(), value)),
            None => forward_range_header = true,
        }
    }

    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock is after 1970")
        .as_secs();
    let expire = pairs
        .iter()
        .find_map(|(key, value)| (key == "expire").then_some(value.as_str()));
    if is_expired(expire, now_secs) {
        return Err(ProxyError::Expired);
    }

    let url = upstream_url(path, &pairs, &state.config)?;
    let host = url.host_str().unwrap_or_default();
    if !is_video_host(host) {
        return Err(ProxyError::HostNotAllowed(host.to_string()));
    }
    let user_agent = if pairs
        .iter()
        .any(|(key, value)| key == "c" && value == "ANDROID")
    {
        ANDROID_USER_AGENT
    } else {
        USER_AGENT
    };
    let mut upstream = state.client.get(url).header(header::USER_AGENT, user_agent);
    if forward_range_header && let Some(value) = range_header {
        upstream = upstream.header(header::RANGE, value);
    }
    let upstream_response = upstream.send().await?;
    let headers = upstream_response.headers().clone();
    let mut status = upstream_response.status();
    crate::proxy_error::refuse_redirect(status)?;

    let content_range = if range_header.is_some() && status == StatusCode::OK {
        client_range.and_then(|range| {
            content_length.filter(|clen| *clen > 0).map(|clen| {
                let end = range.end.unwrap_or(clen - 1).min(clen - 1);
                format!("bytes {}-{end}/{clen}", range.start)
            })
        })
    } else {
        None
    };
    if content_range.is_some() {
        status = StatusCode::PARTIAL_CONTENT;
    }

    let mut response = Response::builder()
        .status(status)
        .body(Body::from_stream(upstream_response.bytes_stream()))
        .expect("a built response is valid");
    *response.headers_mut() = response_headers(&headers, content_range.as_deref());
    Ok(response)
}

/// Whether `host` may serve video: `googlevideo.com` or a subdomain of it.
pub(crate) fn is_video_host(host: &str) -> bool {
    is_host_under(host, "googlevideo.com")
}

#[cfg(test)]
mod tests {
    use super::is_video_host;

    #[test]
    fn video_hosts() {
        assert!(
            is_video_host("rr1---sn-abc.googlevideo.com"),
            "googlevideo subdomains serve video"
        );
        assert!(
            is_video_host("googlevideo.com"),
            "the domain itself serves video"
        );
        assert!(
            !is_video_host("i.ytimg.com"),
            "image hosts do not serve video"
        );
        assert!(
            !is_video_host("youtube.com"),
            "youtube.com does not serve video"
        );
    }
}
