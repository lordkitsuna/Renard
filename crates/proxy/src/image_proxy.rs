//! The `GET /{image path}` passthrough handler.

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

/// The request path prefixes the image proxy serves.
pub(crate) const IMAGE_PATH_PREFIXES: [&str; 4] = ["/vi/", "/vi_webp/", "/photo_id/", "/photo/"];

/// Whether a request path is an image path.
pub(crate) fn is_image_path(path: &str) -> bool {
    IMAGE_PATH_PREFIXES
        .iter()
        .any(|prefix| path.starts_with(prefix))
}

/// Fetches an image from the `host` query parameter and streams it back.
pub async fn image_proxy(
    State(state): State<ProxyState>,
    request: Request,
) -> Result<Response, ProxyError> {
    let path = request.uri().path();
    if !is_image_path(path) {
        return Err(ProxyError::PathNotAllowed(path.to_string()));
    }
    let query = request.uri().query().unwrap_or("");
    let pairs = query_pairs(query);
    let url = upstream_url(path, &pairs, &state.config)?;
    let upstream_response = state
        .client
        .get(url)
        .header(header::USER_AGENT, USER_AGENT)
        .send()
        .await?;
    let headers = upstream_response.headers().clone();
    let status = upstream_response.status();
    let mut response = Response::builder()
        .status(status)
        .body(Body::from_stream(upstream_response.bytes_stream()))
        .expect("a built response is valid");
    *response.headers_mut() = response_headers(&headers, None);
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::is_image_path;

    #[test]
    fn image_paths_are_recognised() {
        for path in [
            "/vi/dQw4w9WgXcQ/hqdefault.jpg",
            "/vi_webp/abc/0.jpg",
            "/photo_id/UCxyz/c120",
            "/photo/abc/c90",
        ] {
            assert!(is_image_path(path), "{path} is an image path");
        }
    }

    #[test]
    fn other_paths_are_not_image_paths() {
        for path in ["/videoplayback", "/", "/etc/passwd", "/vi"] {
            assert!(!is_image_path(path), "{path} is not an image path");
        }
    }
}
