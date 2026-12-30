//! Errors returned by proxy handlers.

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};

use crate::cors::cors_headers;

/// Errors returned by proxy handlers.
#[derive(Debug, thiserror::Error)]
pub enum ProxyError {
    /// The `host` query parameter is missing.
    #[error("missing host parameter")]
    MissingHost,
    /// The host in the `host` query parameter is not allowed.
    #[error("host not allowed: {0}")]
    HostNotAllowed(String),
    /// The range is not a parseable byte range.
    #[error("bad range: {0}")]
    BadRange(String),
    /// The `qhash` query parameter is missing or does not match.
    #[error("bad qhash")]
    BadQueryHash,
    /// The `expire` query parameter is in the past.
    #[error("expired")]
    Expired,
    /// The `host` query parameter does not form a valid URL.
    #[error(transparent)]
    BadUrl(#[from] url::ParseError),
    /// The request path is not of the form this route serves.
    #[error("bad path")]
    BadPath,
    /// The upstream answered a redirect; media routes refuse redirects
    /// instead of following them to another host.
    #[error("redirect refused")]
    RedirectRefused,
    /// The range cannot be served from a file of this length (the length
    /// when known): 416 with `Content-Range: bytes */LENGTH`.
    #[error("range not satisfiable")]
    RangeNotSatisfiable(Option<u64>),
    /// The upstream request failed.
    #[error("upstream request failed")]
    Upstream(#[from] reqwest::Error),
}

/// Refuses an upstream redirect the client would get as is: the proxy
/// client stops at a redirect its allowlist refuses, and the response
/// headers drop `Location`, so the client would get a 3xx going nowhere.
/// A 304 is no redirect and passes.
pub(crate) fn refuse_redirect(status: StatusCode) -> Result<(), ProxyError> {
    if status.is_redirection() && status != StatusCode::NOT_MODIFIED {
        return Err(ProxyError::RedirectRefused);
    }
    Ok(())
}

impl IntoResponse for ProxyError {
    fn into_response(self) -> Response {
        // A refused redirect is the upstream misbehaving, not the client.
        let status = match self {
            ProxyError::Upstream(_) | ProxyError::RedirectRefused => StatusCode::BAD_GATEWAY,
            ProxyError::RangeNotSatisfiable(_) => StatusCode::RANGE_NOT_SATISFIABLE,
            _ => StatusCode::BAD_REQUEST,
        };
        let content_range = match self {
            ProxyError::RangeNotSatisfiable(Some(clen)) => {
                axum::http::HeaderValue::from_str(&format!("bytes */{clen}")).ok()
            }
            _ => None,
        };
        let mut response = (status, self.to_string()).into_response();
        response.headers_mut().extend(cors_headers());
        if let Some(value) = content_range {
            response
                .headers_mut()
                .insert(axum::http::header::CONTENT_RANGE, value);
        }
        response
    }
}

#[cfg(test)]
#[path = "proxy_error_tests.rs"]
mod proxy_error_tests;
