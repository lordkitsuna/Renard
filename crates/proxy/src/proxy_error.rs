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
    /// The upstream request failed.
    #[error("upstream request failed")]
    Upstream(#[from] reqwest::Error),
}

impl IntoResponse for ProxyError {
    fn into_response(self) -> Response {
        let status = if matches!(self, ProxyError::Upstream(_)) {
            StatusCode::BAD_GATEWAY
        } else {
            StatusCode::BAD_REQUEST
        };
        let mut response = (status, self.to_string()).into_response();
        response.headers_mut().extend(cors_headers());
        response
    }
}
