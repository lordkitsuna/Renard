//! The JSON error body returned by the public API on failure.

use axum::http::StatusCode;
use axum::http::header;
use axum::response::IntoResponse;
use axum::response::Json;
use axum::response::Response;
use extractor::ExtractError;
use relay::RelayError;
use serde::Serialize;

/// A failure of a public API request, mapped to a status code, a short
/// machine-readable kind and a human-readable message.
#[derive(Debug)]
pub struct ApiError {
    status: StatusCode,
    kind: &'static str,
    message: String,
}

impl ApiError {
    /// A request the server cannot act on (e.g. an invalid video ID).
    pub fn invalid_request(message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, "invalid_request", message)
    }

    /// A request without valid credentials.
    pub fn unauthorized(message: impl Into<String>) -> Self {
        Self::new(StatusCode::UNAUTHORIZED, "unauthorized", message)
    }

    /// A request for a video that does not exist.
    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(StatusCode::NOT_FOUND, "not_found", message)
    }

    /// The client is sending requests too fast; wait before retrying.
    pub fn too_many_requests(retry_after: u64) -> Response {
        let body = ErrorBody {
            error: "too_many_requests",
            message: "too many requests, slow down".to_string(),
        };
        (
            StatusCode::TOO_MANY_REQUESTS,
            [(header::RETRY_AFTER, retry_after.to_string())],
            Json(body),
        )
            .into_response()
    }

    /// A video that exists but cannot be served.
    pub fn unavailable(message: impl Into<String>) -> Self {
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, "unavailable", message)
    }

    /// A failure while talking to the upstream service.
    pub fn upstream(message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_GATEWAY, "upstream", message)
    }

    /// A temporary upstream failure (the upstream is throttling us).
    pub fn throttled(message: impl Into<String>) -> Self {
        Self::new(StatusCode::SERVICE_UNAVAILABLE, "throttled", message)
    }

    /// Every SponsorBlock server failed (SponsorBlock relay).
    pub fn all_servers_down() -> Self {
        Self::new(
            StatusCode::BAD_GATEWAY,
            "all_servers_down",
            "All SponsorBlock servers are down",
        )
    }

    fn new(status: StatusCode, kind: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            kind,
            message: message.into(),
        }
    }
}

/// The JSON body of an error response: the short kind and the human message.
#[derive(Serialize)]
struct ErrorBody {
    error: &'static str,
    message: String,
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let body = ErrorBody {
            error: self.kind,
            message: self.message,
        };
        (self.status, Json(body)).into_response()
    }
}

impl From<RelayError> for ApiError {
    fn from(error: RelayError) -> Self {
        match error {
            RelayError::AllServersDown => ApiError::all_servers_down(),
            RelayError::InvalidJson => ApiError::upstream("upstream error"),
        }
    }
}

impl From<ExtractError> for ApiError {
    fn from(error: ExtractError) -> Self {
        match error {
            ExtractError::NotFound => ApiError::not_found("video not found"),
            ExtractError::Unavailable { reason } => ApiError::unavailable(reason),
            ExtractError::Upstream(_) => ApiError::upstream("upstream error"),
            ExtractError::BadNextPage => ApiError::invalid_request("invalid nextpage"),
            ExtractError::BadTabData => ApiError::invalid_request("invalid data"),
            ExtractError::Throttled => {
                ApiError::throttled("YouTube is rate limiting this server; try again later")
            }
        }
    }
}
