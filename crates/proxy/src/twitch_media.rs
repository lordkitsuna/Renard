//! The `GET /twitch/{*rest}` media route: Twitch segments, init maps and
//! media parts, streamed through the proxy. The upstream path is the request
//! path minus the `/twitch` prefix; the host comes from the `host` query
//! pair, so the URLs the variant playlists produced round-trip unchanged.
//! On top of the shared host allowlist this route only ever fetches the two
//! Twitch CDN suffixes over https.

use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::header;
use axum::response::Response;

use crate::host_match::is_host_under;
use crate::proxy_error::ProxyError;
use crate::query_pairs::query_pairs;
use crate::response_headers::response_headers;
use crate::upstream_url::upstream_url;
use crate::video_playback::{ProxyState, USER_AGENT};

/// The path prefix this family of URLs is served under.
const TWITCH_PREFIX: &str = "/twitch";
/// The only upstream host suffixes this route fetches from.
const TWITCH_DOMAINS: [&str; 2] = ["ttvnw.net", "jtvnw.net"];

/// Whether `host` is one of the Twitch CDN suffixes or a subdomain of one.
fn is_twitch_host(host: &str) -> bool {
    TWITCH_DOMAINS
        .iter()
        .any(|domain| is_host_under(host, domain))
}

/// Fetches the Twitch media object the rewritten playlist points at and
/// streams it back, translating the client `Range` header verbatim.
pub async fn twitch_media(
    State(state): State<ProxyState>,
    request: Request,
) -> Result<Response, ProxyError> {
    let uri = request.uri();
    let path = uri
        .path()
        .strip_prefix(TWITCH_PREFIX)
        .filter(|path| path.starts_with('/'))
        .ok_or(ProxyError::BadPath)?;
    let pairs = query_pairs(uri.query().unwrap_or(""));
    let url = upstream_url(path, &pairs, &state.config)?;
    let host = url.host_str().unwrap_or("");
    if !is_twitch_host(host) {
        return Err(ProxyError::HostNotAllowed(host.to_string()));
    }
    let mut upstream = state.client.get(url).header(header::USER_AGENT, USER_AGENT);
    if let Some(range) = request.headers().get(header::RANGE) {
        upstream = upstream.header(header::RANGE, range);
    }
    let upstream_response = upstream.send().await?;
    let headers = upstream_response.headers().clone();
    let mut response = Response::builder()
        .status(upstream_response.status())
        .body(Body::from_stream(upstream_response.bytes_stream()))
        .expect("a built response is valid");
    *response.headers_mut() = response_headers(&headers, None);
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn twitch_hosts_only_under_the_two_suffixes() {
        for host in [
            "ttvnw.net",
            "usher.ttvnw.net",
            "dlh-nl-1-1.ttvnw.net",
            "jtvnw.net",
            "production-hls.jtvnw.net",
        ] {
            assert!(is_twitch_host(host), "{host} is allowed");
        }
        for host in [
            "evil.com",
            "evil-ttvnw.net",
            "jtvnw.net.evil.example",
            "googlevideo.com",
            "ttv nw.net",
        ] {
            assert!(!is_twitch_host(host), "{host} is refused");
        }
    }
}
