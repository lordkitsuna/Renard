//! The proxy response headers: CORS plus the allowed upstream headers.

use axum::http::{HeaderMap, HeaderValue, header};

use crate::cors::cors_headers;

/// Upstream response headers copied back to the client.
pub(crate) const RESPONSE_HEADERS: [&str; 8] = [
    "content-type",
    "content-length",
    "content-range",
    "accept-ranges",
    "last-modified",
    "etag",
    "expires",
    "cache-control",
];

/// The response headers: the CORS headers, the allowed upstream headers and
/// the computed `content-range` (which overrides the upstream one).
pub(crate) fn response_headers(upstream: &HeaderMap, content_range: Option<&str>) -> HeaderMap {
    let mut headers = cors_headers();
    for name in RESPONSE_HEADERS {
        if let Some(value) = upstream.get(name) {
            headers.insert(name, HeaderValue::from(value));
        }
    }
    if let Some(value) = content_range
        && let Ok(value) = HeaderValue::try_from(value)
    {
        headers.insert(header::CONTENT_RANGE, value);
    }
    headers
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::header::HeaderName;

    fn upstream(pairs: &[(&str, &str)]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for (name, value) in pairs {
            let name = HeaderName::try_from(*name).expect("valid header name");
            let value = HeaderValue::try_from(*value).expect("valid header value");
            headers.insert(name, value);
        }
        headers
    }

    #[test]
    fn copies_allowed_upstream_headers_and_adds_cors() {
        let upstream = upstream(&[("content-type", "audio/mp4"), ("content-length", "1024")]);
        let headers = response_headers(&upstream, None);
        assert_eq!(
            headers.get(header::CONTENT_TYPE),
            Some(&HeaderValue::from_static("audio/mp4"))
        );
        assert_eq!(
            headers.get(header::CONTENT_LENGTH),
            Some(&HeaderValue::from_static("1024"))
        );
        assert_eq!(
            headers.get(header::ACCESS_CONTROL_ALLOW_ORIGIN),
            Some(&HeaderValue::from_static("*"))
        );
    }

    #[test]
    fn content_range_overrides_the_upstream_one() {
        let upstream = upstream(&[("content-range", "bytes 0-9/10")]);
        let headers = response_headers(&upstream, Some("bytes 10-19/20"));
        assert_eq!(
            headers.get(header::CONTENT_RANGE),
            Some(&HeaderValue::from_static("bytes 10-19/20"))
        );
    }

    #[test]
    fn does_not_copy_other_upstream_headers() {
        let upstream = upstream(&[("set-cookie", "a=b"), ("alt-svc", "h2=\":80\"")]);
        let headers = response_headers(&upstream, None);
        assert!(
            headers.get(header::SET_COOKIE).is_none(),
            "set-cookie must not be copied"
        );
        assert!(
            headers.get("alt-svc").is_none(),
            "alt-svc must not be copied"
        );
    }
}
