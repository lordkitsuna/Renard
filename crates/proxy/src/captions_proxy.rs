//! The caption passthrough handler (prefs-3): `/api/timedtext` on YouTube
//! itself. Before this route caption URLs fell through to the image
//! handler, which refuses YouTube's host, so subtitles through the proxy
//! never loaded for any client.

use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::header;
use axum::response::Response;

use crate::ProxyState;
use crate::proxy_error::ProxyError;
use crate::query_pairs::query_pairs;
use crate::response_headers::response_headers;
use crate::upstream_url::upstream_url;
use crate::video_playback::USER_AGENT;

/// The only path this handler serves.
pub(crate) const CAPTIONS_PATH: &str = "/api/timedtext";

/// Whether `host` is YouTube's own caption host (exactly; no subdomains, so
/// the route cannot reach any other YouTube service).
pub(crate) fn is_captions_host(host: &str) -> bool {
    host == "www.youtube.com" || host == "youtube.com"
}

/// Fetches one caption file from YouTube and streams it back.
pub async fn captions_proxy(
    State(state): State<ProxyState>,
    request: Request,
) -> Result<Response, ProxyError> {
    let query = request.uri().query().unwrap_or("");
    let pairs = query_pairs(query);
    let url = upstream_url(CAPTIONS_PATH, &pairs, &state.config)?;
    let host = url.host_str().unwrap_or_default();
    if !is_captions_host(host) {
        return Err(ProxyError::HostNotAllowed(host.to_string()));
    }
    let upstream_response = state
        .client
        .get(url)
        .header(header::USER_AGENT, USER_AGENT)
        .send()
        .await?;
    let headers = upstream_response.headers().clone();
    let status = upstream_response.status();
    crate::proxy_error::refuse_redirect(status)?;
    let mut response = Response::builder()
        .status(status)
        .body(Body::from_stream(upstream_response.bytes_stream()))
        .expect("a built response is valid");
    *response.headers_mut() = response_headers(&headers, None);
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::is_captions_host;

    #[test]
    fn only_youtube_itself_serves_captions() {
        assert!(is_captions_host("www.youtube.com"));
        assert!(is_captions_host("youtube.com"));
        for host in [
            "music.youtube.com",
            "i.ytimg.com",
            "rr1---sn-abc.googlevideo.com",
            "youtube.com.evil.com",
        ] {
            assert!(!is_captions_host(host), "{host}");
        }
    }
}
