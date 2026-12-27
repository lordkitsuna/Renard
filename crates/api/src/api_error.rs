//! The JSON error body returned by the public API on failure.

use axum::Extension;
use axum::http::StatusCode;
use axum::http::header;
use axum::response::IntoResponse;
use axum::response::Json;
use axum::response::Response;
use extractor::ExtractError;
use extractor::UnavailableKind;
use relay::RelayError;
use serde::Serialize;

use crate::error_code::{ErrorCode, YOUTUBE_SESSION_EXPIRED, code_for_kind};

/// A failure of a public API request, mapped to a status code, a short
/// machine-readable kind and a human-readable message.
#[derive(Debug)]
pub struct ApiError {
    status: StatusCode,
    kind: &'static str,
    message: String,
    user_facing: bool,
    /// Why a video can't be played, for clients that act on it
    /// (`age_restricted`, `members_only`, ...); absent otherwise.
    reason: Option<&'static str>,
    /// The `code` of `/x/` answers when neither the reason nor the kind
    /// says it.
    code: Option<&'static str>,
}

impl ApiError {
    /// The HTTP status code the error maps to.
    pub fn status(&self) -> StatusCode {
        self.status
    }

    /// The human-readable message of the error.
    pub fn message(&self) -> &str {
        &self.message
    }

    /// A request the server cannot act on (e.g. an invalid video ID).
    pub fn invalid_request(message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, "invalid_request", message)
    }

    /// A request without valid credentials.
    pub fn unauthorized(message: impl Into<String>) -> Self {
        Self::new(StatusCode::UNAUTHORIZED, "unauthorized", message)
    }

    /// A request the server understood but the current account state (or
    /// the upstream moderation layer) refuses (409/422).
    pub fn conflict(status: StatusCode, message: impl Into<String>) -> Self {
        let kind = if status == StatusCode::UNPROCESSABLE_ENTITY {
            "unprocessable"
        } else {
            "conflict"
        };
        Self::new(status, kind, message)
    }

    /// A request the caller may not make (403), such as another site's
    /// page posting with this site's session cookie.
    pub fn forbidden(message: impl Into<String>) -> Self {
        Self::new(StatusCode::FORBIDDEN, "forbidden", message)
    }

    /// A request for a video that does not exist.
    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(StatusCode::NOT_FOUND, "not_found", message)
    }

    /// The client is sending requests too fast; wait before retrying.
    pub fn too_many_requests(retry_after: u64) -> Response {
        let body = ErrorBody {
            error: "too_many_requests".to_string(),
            reason: None,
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

    /// A live stream that exists but is not streaming right now (503: the
    /// caller can retry later, unlike [`ApiError::unavailable`]).
    pub fn service_unavailable(message: impl Into<String>) -> Self {
        Self::new(StatusCode::SERVICE_UNAVAILABLE, "unavailable", message)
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
            user_facing: false,
            reason: None,
            code: None,
        }
    }

    /// The stable `code` the `/x/` routes answer (see `error_code`).
    fn code(&self) -> &'static str {
        self.code
            .or(self.reason)
            .unwrap_or_else(|| code_for_kind(self.status, self.kind))
    }

    /// The machine-readable reason a video can't be played, if any.
    pub fn reason(&self) -> Option<&'static str> {
        self.reason
    }

    /// Sets the machine-readable reason.
    #[must_use]
    pub fn with_reason(mut self, reason: &'static str) -> Self {
        self.reason = Some(reason);
        self
    }

    /// Sets the `code` of the `/x/` answer, where the kind is too coarse.
    #[must_use]
    pub(crate) fn with_code(mut self, code: &'static str) -> Self {
        self.code = Some(code);
        self
    }

    /// The status the `/x/` routes answer for the error's reason: 403 for
    /// a refusal that won't change by retrying, 404 for a removed video,
    /// 503 for an offline stream or a bot check (both pass with time).
    /// The Piped routes keep their historic
    /// statuses for LibreTube and only gain the reason.
    #[must_use]
    pub fn with_reason_status(mut self) -> Self {
        self.status = match self.reason {
            Some("age_restricted" | "members_only" | "private" | "geo_blocked") => {
                StatusCode::FORBIDDEN
            }
            Some("removed") => StatusCode::NOT_FOUND,
            Some("offline" | "bot_check") => StatusCode::SERVICE_UNAVAILABLE,
            _ => self.status,
        };
        self
    }

    /// Marks the error as shown to an end user (LibreTube-style): the JSON
    /// body's `error` field carries the message text, not the kind.
    #[must_use]
    pub fn user_facing(mut self) -> Self {
        self.user_facing = true;
        self
    }
}

/// The JSON body of an error response: the short kind and the human message.
#[derive(Serialize)]
struct ErrorBody {
    error: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<&'static str>,
    message: String,
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let code = ErrorCode(self.code());
        let error = if self.user_facing {
            self.message.clone()
        } else {
            self.kind.to_string()
        };
        let body = ErrorBody {
            error,
            reason: self.reason,
            message: self.message,
        };
        (self.status, Extension(code), Json(body)).into_response()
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

/// What API clients (and the web UI) are told about an age-restricted
/// video: YouTube refuses to stream these to Renard even signed in.
pub const AGE_RESTRICTED_MESSAGE: &str = "This video is age-restricted. YouTube does not allow \
     age-restricted videos to be played through this server.";

/// The `reason` an API client is given for a kind of refusal.
pub fn reason_name(kind: UnavailableKind) -> &'static str {
    match kind {
        UnavailableKind::AgeRestricted => "age_restricted",
        UnavailableKind::MembersOnly => "members_only",
        UnavailableKind::Private => "private",
        UnavailableKind::Removed => "removed",
        UnavailableKind::GeoBlocked => "geo_blocked",
        UnavailableKind::Offline => "offline",
        // A refusal of the server for now keeps the generic name clients
        // already know (fix-guest-cutoff added the kind).
        UnavailableKind::Refused | UnavailableKind::Other => "unavailable",
    }
}

impl From<ExtractError> for ApiError {
    fn from(error: ExtractError) -> Self {
        // YouTube refusing this server's address for now, not the video:
        // reason "bot_check" (was "unavailable"); the `/x/` routes answer
        // it with 503, the Piped routes keep their historic status.
        if error.is_bot_check() {
            let message = match error {
                ExtractError::Unavailable { reason, .. } => reason,
                _ => String::new(),
            };
            return ApiError::unavailable(message).with_reason("bot_check");
        }
        let reason = error.unavailable_kind().map(reason_name);
        let mapped = Self::from_extract(error);
        match reason {
            Some(reason) => mapped.with_reason(reason),
            None => mapped,
        }
    }
}

impl ApiError {
    /// The status, kind and message for an extractor failure.
    fn from_extract(error: ExtractError) -> Self {
        match error {
            ExtractError::NotFound => ApiError::not_found("video not found"),
            error @ ExtractError::Unavailable { .. } if error.is_age_restricted() => {
                ApiError::unavailable(AGE_RESTRICTED_MESSAGE)
            }
            ExtractError::Unavailable { reason, .. } => ApiError::unavailable(reason),
            ExtractError::Upstream(_) => ApiError::upstream("upstream error"),
            ExtractError::BadNextPage => ApiError::invalid_request("invalid nextpage"),
            ExtractError::BadTabData => ApiError::invalid_request("invalid data"),
            ExtractError::Throttled => {
                ApiError::throttled("YouTube is rate limiting this server; try again later")
            }
            // The botguard reason names local paths and sidecar stderr:
            // it never goes to a client (yt-sabr-4a).
            ExtractError::Botguard { .. } => ApiError::upstream("upstream error"),
            ExtractError::CredentialsUnsupported => ApiError::upstream("upstream error"),
            ExtractError::CredentialsRejected => {
                ApiError::unavailable("YouTube did not accept your account cookies")
                    .with_code(YOUTUBE_SESSION_EXPIRED)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use axum::body::to_bytes;
    use axum::response::IntoResponse;

    use super::ApiError;

    /// The pre-account constructors must keep the `error` field as the short
    /// kind (only the account routes set the readable text in both fields).
    #[tokio::test]
    async fn legacy_error_body_is_unchanged() {
        let response = ApiError::invalid_request("video not found").into_response();
        let bytes = to_bytes(response.into_body(), 4096)
            .await
            .expect("the body reads");
        let body = std::str::from_utf8(&bytes).expect("the body is UTF-8");
        assert_eq!(
            body, r#"{"error":"invalid_request","message":"video not found"}"#,
            "the legacy constructor keeps the kind in `error`"
        );
    }

    /// An age refusal gets the plain explanation, not YouTube's "Sign in
    /// to confirm your age" (signing in does not help here).
    #[tokio::test]
    async fn age_restricted_videos_get_a_clear_message() {
        let error = extractor::ExtractError::unavailable("Sign in to confirm your age".to_owned());
        let response = ApiError::from(error).into_response();
        let bytes = to_bytes(response.into_body(), 4096)
            .await
            .expect("the body reads");
        let body = std::str::from_utf8(&bytes).expect("the body is UTF-8");
        assert!(
            body.contains("This video is age-restricted.") && !body.contains("Sign in"),
            "{body}"
        );
    }

    /// The signed-in errors (yt-auth-1) map without leaking anything.
    #[tokio::test]
    async fn credential_errors_map_to_generic_bodies() {
        for (error, expected) in [
            (
                extractor::ExtractError::CredentialsUnsupported,
                r#"{"error":"upstream","message":"upstream error"}"#,
            ),
            (
                extractor::ExtractError::CredentialsRejected,
                r#"{"error":"unavailable","message":"YouTube did not accept your account cookies"}"#,
            ),
        ] {
            let response = ApiError::from(error).into_response();
            let bytes = to_bytes(response.into_body(), 4096)
                .await
                .expect("the body reads");
            let body = std::str::from_utf8(&bytes).expect("the body is UTF-8");
            assert_eq!(body, expected);
        }
    }

    /// YouTube's bot check refuses this server's address for now: reason
    /// "bot_check" everywhere, 503 on the `/x/` routes.
    #[test]
    fn a_bot_check_is_a_temporary_refusal() {
        let error = ApiError::from(extractor::ExtractError::unavailable(
            "Sign in to confirm you\u{2019}re not a bot",
        ));
        assert_eq!(
            error.status(),
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            "the Piped routes keep their historic status"
        );
        assert_eq!(error.reason(), Some("bot_check"));
        let precise = ApiError::from(extractor::ExtractError::unavailable(
            "Sign in to confirm you're not a bot",
        ))
        .with_reason_status();
        assert_eq!(
            precise.status(),
            axum::http::StatusCode::SERVICE_UNAVAILABLE
        );
        assert!(error.message().contains("not a bot"));
        let other = ApiError::from(extractor::ExtractError::unavailable("Video unavailable"));
        assert_eq!(
            other.status(),
            axum::http::StatusCode::INTERNAL_SERVER_ERROR
        );
    }
}
