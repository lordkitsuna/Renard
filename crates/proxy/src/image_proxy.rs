//! The image passthrough handler.
//!
//! Any request path is accepted; the upstream host comes from the `host`
//! query parameter and must be an image domain.

use axum::extract::{Request, State};
use axum::http::header;
use axum::response::Response;

use crate::ProxyState;
use crate::host_match::is_host_under;
use crate::image_cache::{Lookup, serve};
use crate::proxy_error::ProxyError;
use crate::query_pairs::query_pairs;
use crate::upstream_url::upstream_url;
use crate::video_playback::USER_AGENT;

/// The image domains the proxy serves.
pub(crate) const IMAGE_DOMAINS: [&str; 4] = [
    "ytimg.com",
    "ggpht.com",
    "googleusercontent.com",
    "dearrow-thumb.ajay.app",
];

/// The chat image hosts the same route serves: Twitch badges and native
/// emotes (the chat page builds those URLs against this route), and the
/// BTTV, FFZ and 7TV emote CDNs the chat assets are signed for.
pub(crate) const CHAT_IMAGE_DOMAINS: [&str; 4] = [
    "static-cdn.jtvnw.net",
    "cdn.betterttv.net",
    "cdn.frankerfacez.com",
    "cdn.7tv.app",
];

/// Whether `host` is one of the image or chat image domains or a
/// subdomain of one.
pub(crate) fn is_image_host(host: &str) -> bool {
    IMAGE_DOMAINS
        .iter()
        .chain(CHAT_IMAGE_DOMAINS.iter())
        .any(|domain| is_host_under(host, domain))
}

/// Fetches an image from the `host` query parameter and streams it back.
///
/// Any path is accepted; the host must be an image domain.
pub async fn image_proxy(
    State(state): State<ProxyState>,
    request: Request,
) -> Result<Response, ProxyError> {
    let path = request.uri().path();
    let query = request.uri().query().unwrap_or("");
    let pairs = query_pairs(query);
    let url = upstream_url(path, &pairs, &state.config)?;
    let host = url.host_str().unwrap_or_default();
    if !is_image_host(host) {
        return Err(ProxyError::HostNotAllowed(host.to_string()));
    }
    let key = url.to_string();
    let cache = state.image_cache.as_deref();
    let admit = match cache.map(|cache| cache.lookup(&key, std::time::Instant::now())) {
        Some(Lookup::Hit(response)) => return Ok(response),
        Some(Lookup::Miss { admit }) => admit,
        None => false,
    };
    let upstream_response = state
        .client
        .get(url)
        .header(header::USER_AGENT, USER_AGENT)
        .send()
        .await?;
    crate::proxy_error::refuse_redirect(upstream_response.status())?;
    let headers = upstream_response.headers().clone();
    Ok(serve(cache, &key, admit, upstream_response, headers).await?)
}

#[cfg(test)]
mod tests {
    use super::is_image_host;

    #[test]
    fn image_hosts_are_recognised() {
        for host in [
            "i.ytimg.com",
            "i9.ytimg.com",
            "yt3.ggpht.com",
            "yt3.googleusercontent.com",
            "dearrow-thumb.ajay.app",
        ] {
            assert!(is_image_host(host), "{host} is an image host");
        }
    }

    #[test]
    fn other_hosts_are_not_image_hosts() {
        for host in [
            "rr1---sn-abc.googlevideo.com",
            "youtube.com",
            "evilytimg.com",
            "ytimg.com.evil.com",
            "usher.ttvnw.net",
            "video-weaver.fra05.hls.ttvnw.net",
            "production.jtvnw.net",
            "evil7tv.app",
        ] {
            assert!(!is_image_host(host), "{host} is not an image host");
        }
    }

    /// Twitch chat badges and emotes (native, BTTV, FFZ, 7TV) reach this
    /// route: before, they were refused with 400 "host not allowed".
    #[test]
    fn chat_image_hosts_are_image_hosts() {
        for host in [
            "static-cdn.jtvnw.net",
            "cdn.betterttv.net",
            "cdn.frankerfacez.com",
            "cdn.7tv.app",
        ] {
            assert!(is_image_host(host), "{host} is a chat image host");
        }
    }
}
