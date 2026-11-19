//! Watch-history submission for the web player (`POST /ui/history`).

use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use extractor::Extractor;

use api::{
    ApiState, PeerAddr, WebSession, WebSessionRejection, parse_form, record_web_watch,
    request_origin_ok, verify_csrf,
};

use model::VideoId;

/// Maximum duration in seconds a watch-history position may reference.
const MAX_SECONDS: i64 = 86_400;

/// A position/duration pair clamped into a safe range.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ClampedWatch {
    pub(crate) position: u64,
    pub(crate) duration: Option<u64>,
}

/// Clamp a client-supplied `position` and optional `duration` (both seconds).
///
/// Never fails: out-of-range values are clamped, never rejected.
/// `position` is bounded by `duration` when present, otherwise by
/// [`MAX_SECONDS`]; `duration` itself is bounded by [`MAX_SECONDS`].
pub(crate) fn clamp_watch(position: i64, duration: Option<i64>) -> ClampedWatch {
    let duration = duration.map(|d| d.clamp(0, MAX_SECONDS) as u64);
    let max_position = duration.map_or(MAX_SECONDS, |d| d as i64);
    let position = (position.max(0)).min(max_position) as u64;
    ClampedWatch { position, duration }
}

/// Maximum request body size for the history form (bytes).
const MAX_HISTORY_BODY: usize = 4 * 1024;

pub(crate) fn history_body_too_large(len: usize) -> bool {
    len > MAX_HISTORY_BODY
}

/// The 403 text for a cross-site request.
const CROSS_SITE: &str = "Cross-site request rejected.";
/// The 403 text for a missing or wrong CSRF token.
const INVALID_CSRF: &str = "Invalid CSRF token.";
/// The 413 text for an oversized form body.
const TOO_LARGE: &str = "The request body is too large.";
/// The 400 text for an invalid video id.
const INVALID_REQUEST: &str = "Invalid request sent.";
/// The longest title (characters) the player form may carry into a row.
const MAX_TITLE_CHARS: usize = 200;

/// `POST /ui/history`: the web player's watch-history form post. The checks
/// run in the same order as the other form posts — the database, the body
/// size, the Origin or Referer, the cookie session, the constant-time CSRF
/// match, then the video id — after which the position and duration are
/// clamped and the row is written with the same core as `POST /x/history`.
/// A success or a disabled-history no-op is a `204`; a missing session is a
/// bare `401` (never a redirect), and every other failure is a plain-text
/// error, none with internals.
pub async fn history_post<E>(
    state: State<ApiState<E>>,
    session: Result<WebSession, WebSessionRejection>,
    peer: PeerAddr,
    headers: HeaderMap,
    body: Bytes,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    if state.db.is_none() {
        return crate::pages::not_enabled_page();
    }
    if history_body_too_large(body.len()) {
        return crate::subscriptions::text(StatusCode::PAYLOAD_TOO_LARGE, TOO_LARGE);
    }
    let trust = state.limits.trust_forwarded_for();
    if !request_origin_ok(&headers, peer, trust) {
        return crate::subscriptions::text(StatusCode::FORBIDDEN, CROSS_SITE);
    }
    let fields = parse_form(&String::from_utf8_lossy(&body));
    let session = match session {
        Ok(session) => session,
        Err(WebSessionRejection::NotEnabled) => return crate::pages::not_enabled_page(),
        Err(WebSessionRejection::Unauthorized) => {
            return StatusCode::UNAUTHORIZED.into_response();
        }
    };
    let Some(csrf) = fields.get("csrf") else {
        return crate::subscriptions::text(StatusCode::FORBIDDEN, INVALID_CSRF);
    };
    if !verify_csrf(&session, csrf) {
        return crate::subscriptions::text(StatusCode::FORBIDDEN, INVALID_CSRF);
    }
    let Some(video_id_raw) = fields.get("video_id") else {
        return crate::subscriptions::text(StatusCode::BAD_REQUEST, INVALID_REQUEST);
    };
    let Ok(video_id) = VideoId::try_new(video_id_raw) else {
        return crate::subscriptions::text(StatusCode::BAD_REQUEST, INVALID_REQUEST);
    };
    let position = fields
        .get("position")
        .and_then(|raw| raw.parse::<i64>().ok())
        .unwrap_or(0);
    let duration = fields
        .get("duration")
        .and_then(|raw| raw.parse::<i64>().ok());
    let clamped = clamp_watch(position, duration);
    let title = fields
        .get("title")
        .map(|raw| raw.chars().take(MAX_TITLE_CHARS).collect::<String>())
        .filter(|title| !title.is_empty());
    let db = state.db.as_ref().expect("the database was checked above");
    let Ok(Some((user, _))) = db.session_user(&session.token_hash).await else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let result = record_web_watch(
        db,
        &user,
        video_id.as_str(),
        clamped.position as i64,
        clamped.duration.map(|d| d as i64),
        title.as_deref(),
    )
    .await;
    if let Err(error) = result {
        return error.into_response();
    }
    StatusCode::NO_CONTENT.into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamps_position_to_duration() {
        let w = clamp_watch(90, Some(60));
        assert_eq!(
            w,
            ClampedWatch {
                position: 60,
                duration: Some(60)
            }
        );
    }

    #[test]
    fn clamps_position_to_cap_without_duration() {
        let w = clamp_watch(999_999, None);
        assert_eq!(
            w,
            ClampedWatch {
                position: MAX_SECONDS as u64,
                duration: None
            }
        );
    }

    #[test]
    fn clamps_negative_position_to_zero() {
        let w = clamp_watch(-5, Some(30));
        assert_eq!(
            w,
            ClampedWatch {
                position: 0,
                duration: Some(30)
            }
        );
    }

    #[test]
    fn clamps_negative_and_huge_duration() {
        assert_eq!(clamp_watch(10, Some(-1)).duration, Some(0));
        assert_eq!(
            clamp_watch(10, Some(999_999)).duration,
            Some(MAX_SECONDS as u64)
        );
        // With a clamped-to-zero duration the position clamps to zero too.
        assert_eq!(clamp_watch(10, Some(-1)).position, 0);
    }

    #[test]
    fn keeps_valid_values_unchanged() {
        let w = clamp_watch(42, Some(200));
        assert_eq!(
            w,
            ClampedWatch {
                position: 42,
                duration: Some(200)
            }
        );
    }

    #[test]
    fn body_size_check() {
        assert!(!history_body_too_large(4 * 1024));
        assert!(history_body_too_large(4 * 1024 + 1));
    }
}
