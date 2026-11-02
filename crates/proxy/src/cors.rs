//! CORS headers for browser clients.

use axum::http::{HeaderMap, header};

/// The CORS headers the proxy adds to every response it sends.
pub fn cors_headers() -> HeaderMap {
    let wildcard = header::HeaderValue::from_static("*");
    let mut headers = HeaderMap::new();
    headers.append(header::ACCESS_CONTROL_ALLOW_ORIGIN, wildcard.clone());
    headers.append(header::ACCESS_CONTROL_ALLOW_HEADERS, wildcard.clone());
    headers.append(header::ACCESS_CONTROL_ALLOW_METHODS, wildcard);
    headers.append(
        header::ACCESS_CONTROL_MAX_AGE,
        header::HeaderValue::from_static("1728000"),
    );
    headers
}
