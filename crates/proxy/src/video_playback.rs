//! The `GET /videoplayback` passthrough handler.

use std::str::FromStr;

use axum::Router;
use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;

use crate::byte_range::ByteRange;
use crate::cors::cors_headers;
use crate::proxy_config::ProxyConfig;
use crate::proxy_error::ProxyError;
use crate::upstream_url::upstream_url;

/// The path the proxy serves.
const PATH: &str = "/videoplayback";
/// User agent sent upstream for regular requests.
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; rv:102.0) Gecko/20100101 Firefox/102.0";
/// User agent sent upstream when the client requested the Android client.
const ANDROID_USER_AGENT: &str = "com.google.android.youtube/1537338816 (Linux; U; Android 13; en_US; ; Build/TQ2A.230505.002; Cronet/113.0.5672.24)";
/// Upstream response headers copied back to the client.
const RESPONSE_HEADERS: [&str; 8] = [
    "content-type",
    "content-length",
    "content-range",
    "accept-ranges",
    "last-modified",
    "etag",
    "expires",
    "cache-control",
];

/// State shared by the proxy handlers.
#[derive(Clone)]
pub struct ProxyState {
    pub client: reqwest::Client,
    pub config: ProxyConfig,
}

/// The axum router of the proxy.
pub fn router(state: ProxyState) -> Router {
    Router::new()
        .route(PATH, get(video_playback).options(preflight))
        .with_state(state)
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
            ByteRange::from_str(text)
        })
        .transpose()?;
    let mut forward_range_header = false;
    if !pairs.iter().any(|(key, _)| key == "range")
        && let Some(range) = client_range
    {
        match range.to_query_value(content_length) {
            Some(value) => pairs.push(("range".to_string(), value)),
            None => forward_range_header = true,
        }
    }

    let url = upstream_url(PATH, &pairs, &state.config)?;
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

/// The response headers: the CORS headers, the allowed upstream headers and
/// the computed `content-range` (which overrides the upstream one).
fn response_headers(upstream: &HeaderMap, content_range: Option<&str>) -> HeaderMap {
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

/// Splits a raw query string into ordered pairs, keeping the percent
/// encoding of the values.
fn query_pairs(query: &str) -> Vec<(String, String)> {
    query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            (key.to_string(), value.to_string())
        })
        .collect()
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
