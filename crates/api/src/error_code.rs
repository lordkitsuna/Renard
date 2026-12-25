//! The stable `code` of `/x/` error bodies (api-app-1, A8): one word a
//! client can act on, whatever the older `error` field holds (a kind on
//! some routes, the message text on others).
//!
//! Only `/x/` answers carry it. The Piped and `/v1/` routes keep their
//! bodies as they are, because existing apps depend on them.

use axum::Json;
use axum::body::{self, Body};
use axum::extract::Request;
use axum::http::StatusCode;
use axum::http::header;
use axum::middleware::Next;
use axum::response::IntoResponse;
use axum::response::Response;
use serde_json::Value;

/// The caller has no valid Renard session (or API key).
pub(crate) const LOGIN_REQUIRED: &str = "login_required";
/// YouTube no longer accepts the viewer's saved cookies.
pub(crate) const YOUTUBE_SESSION_EXPIRED: &str = "youtube_session_expired";
/// The caller must slow down (`Retry-After` says how long to wait).
const TOO_MANY_REQUESTS: &str = "too_many_requests";

/// The largest error body that is rewritten; a longer one is not ours.
const MAX_ERROR_BODY: usize = 64 * 1024;

/// The code of an error answer, handed from the error type to
/// [`add_error_code`] as a response extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ErrorCode(pub(crate) &'static str);

/// The code for an error `kind` answered with `status`.
pub(crate) fn code_for_kind(status: StatusCode, kind: &'static str) -> &'static str {
    match status {
        StatusCode::UNAUTHORIZED => LOGIN_REQUIRED,
        // The chat routes answer their send limit as a "conflict".
        StatusCode::TOO_MANY_REQUESTS => TOO_MANY_REQUESTS,
        _ => kind,
    }
}

/// The code of an error answer that names none itself.
fn code_for_status(status: StatusCode) -> &'static str {
    match status {
        StatusCode::UNAUTHORIZED => LOGIN_REQUIRED,
        StatusCode::FORBIDDEN => "forbidden",
        StatusCode::NOT_FOUND => "not_found",
        StatusCode::CONFLICT => "conflict",
        StatusCode::UNPROCESSABLE_ENTITY => "unprocessable",
        StatusCode::TOO_MANY_REQUESTS => TOO_MANY_REQUESTS,
        StatusCode::BAD_GATEWAY => "upstream",
        status if status.is_client_error() => "invalid_request",
        _ => "unavailable",
    }
}

/// Middleware that adds `code` to the JSON error bodies of the `/x/`
/// routes.
pub(crate) async fn add_error_code(request: Request, next: Next) -> Response {
    let extended = request.uri().path().starts_with("/x/");
    let response = next.run(request).await;
    if extended && is_json_error(&response) {
        with_code(response).await
    } else {
        response
    }
}

/// The JSON error `response` with its `code`; a body without an `error`
/// field is left alone.
async fn with_code(response: Response) -> Response {
    let status = response.status();
    let code = response
        .extensions()
        .get::<ErrorCode>()
        .map_or_else(|| code_for_status(status), |code| code.0);
    let (mut parts, body) = response.into_parts();
    let Ok(bytes) = body::to_bytes(body, MAX_ERROR_BODY).await else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let Ok(Value::Object(mut fields)) = serde_json::from_slice::<Value>(&bytes) else {
        return Response::from_parts(parts, Body::from(bytes));
    };
    if !fields.contains_key("error") || fields.contains_key("code") {
        return Response::from_parts(parts, Body::from(bytes));
    }
    fields.insert("code".to_owned(), Value::from(code));
    parts.headers.remove(header::CONTENT_LENGTH);
    (parts, Json(fields)).into_response()
}

/// Whether `response` is a failure with a JSON body.
fn is_json_error(response: &Response) -> bool {
    let status = response.status();
    (status.is_client_error() || status.is_server_error())
        && response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .is_some_and(|value| value.starts_with("application/json"))
}

#[cfg(test)]
#[path = "error_code_tests.rs"]
mod error_code_tests;
