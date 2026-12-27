//! The plain-text error response of the /v1 routes and the shared
//! authentication helper.

use axum::http::HeaderMap;
use axum::http::StatusCode;
use axum::http::header;
use axum::response::IntoResponse;
use axum::response::Response;

use crate::accounts::{NOT_ENABLED, authenticate, authenticate_session};
use crate::api_error::ApiError;
use crate::config::ApiState;

/// A failure of a /v1 route: a status code plus a short human-readable
/// message, sent as plain text so the client can show it verbatim.
#[derive(Debug)]
pub(crate) struct LtError {
    status: StatusCode,
    message: String,
    /// The `Retry-After` seconds of a rate-limited answer.
    retry_after: Option<u64>,
}

impl LtError {
    fn new(status: StatusCode, message: impl Into<String>) -> Self {
        Self {
            status,
            message: message.into(),
            retry_after: None,
        }
    }

    /// Too many login or register attempts (429), with the seconds to
    /// wait.
    pub(crate) fn limited(retry_after: u64) -> Self {
        Self {
            retry_after: Some(retry_after),
            ..Self::new(
                StatusCode::TOO_MANY_REQUESTS,
                "Too many login attempts. Try again later.",
            )
        }
    }

    /// A malformed or missing request (400).
    pub(crate) fn bad_request(message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, message)
    }

    /// Missing or invalid credentials (401).
    pub(crate) fn unauthorized(message: impl Into<String>) -> Self {
        Self::new(StatusCode::UNAUTHORIZED, message)
    }

    /// A missing account or resource (404).
    pub(crate) fn not_found(message: impl Into<String>) -> Self {
        Self::new(StatusCode::NOT_FOUND, message)
    }

    /// A conflict with existing state (409).
    pub(crate) fn conflict(message: impl Into<String>) -> Self {
        Self::new(StatusCode::CONFLICT, message)
    }

    /// A disabled feature (403).
    pub(crate) fn disabled(message: impl Into<String>) -> Self {
        Self::new(StatusCode::FORBIDDEN, message)
    }

    /// A server-side failure (500).
    pub(crate) fn unavailable(message: impl Into<String>) -> Self {
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, message)
    }
}

impl IntoResponse for LtError {
    fn into_response(self) -> Response {
        let mut response = (
            self.status,
            [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
            self.message,
        )
            .into_response();
        if let Some(seconds) = self.retry_after {
            response
                .headers_mut()
                .insert(header::RETRY_AFTER, seconds.into());
        }
        response
    }
}

impl From<ApiError> for LtError {
    fn from(error: ApiError) -> Self {
        Self::new(error.status(), error.message())
    }
}

/// The authenticated user of the request; a failure is the mapped error.
pub(crate) async fn require_user<E>(
    state: &ApiState<E>,
    headers: &HeaderMap,
) -> Result<db::User, LtError> {
    let (user, _session) = authenticate(state, headers).await?;
    Ok(user)
}

/// The authenticated database and user; a missing database or an invalid
/// token is the mapped error.
pub(crate) async fn authenticated<'a, E>(
    state: &'a ApiState<E>,
    headers: &HeaderMap,
) -> Result<(&'a db::Db, db::User), LtError> {
    let user = require_user(state, headers).await?;
    let db = state
        .db
        .as_ref()
        .ok_or_else(|| LtError::not_found(NOT_ENABLED))?;
    Ok((db, user))
}

/// The authenticated database and user through a real login session; API
/// keys are refused, for /v1/account/delete.
pub(crate) async fn authenticated_session<'a, E>(
    state: &'a ApiState<E>,
    headers: &HeaderMap,
) -> Result<(&'a db::Db, db::User), LtError> {
    let (user, _session) = authenticate_session(state, headers).await?;
    let db = state
        .db
        .as_ref()
        .ok_or_else(|| LtError::not_found(NOT_ENABLED))?;
    Ok((db, user))
}
