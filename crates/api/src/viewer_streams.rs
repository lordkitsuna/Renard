//! A video's streams as the requesting viewer may watch them
//! (fix-kept-streams): a viewer whose YouTube session the keeper holds is
//! fetched as themselves straight away; anyone else as a guest, with one
//! retry as themselves after a guest wall when they saved cookies.
//!
//! The answer to a viewer fetched as themselves is theirs alone: callers
//! must never cache it or serve it to anyone else.
//!
//! log-signed-in-1: every failed signed-in attempt is logged with YouTube's
//! reason and which path ran, and so is a guest wall that no signed-in
//! attempt could follow (the viewer had no cookies).

use std::time::Instant;

use axum::http::HeaderMap;
use extractor::{ExtractError, Extractor, UnavailableKind};
use model::VideoId;
use model::streams::Streams;

use crate::config::ApiState;

/// Streams and whose they are.
pub struct ViewerStreams {
    pub streams: Streams,
    /// Fetched with the viewer's own cookies (private to them).
    pub signed_in: bool,
}

/// How a signed-in fetch failed, for the log line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignedInAttempt {
    /// YouTube did not accept the cookies.
    Rejected,
    /// YouTube asked the signed-in fetch to confirm it is not a bot.
    BotCheck,
    /// Renard is backing off YouTube (rate limited).
    Throttled,
    /// Any other failure.
    Failed,
}

impl SignedInAttempt {
    /// The outcome a signed-in fetch's error stands for.
    pub fn of(error: &ExtractError) -> Self {
        match error {
            ExtractError::CredentialsRejected => Self::Rejected,
            ExtractError::Throttled => Self::Throttled,
            error if error.is_bot_check() => Self::BotCheck,
            _ => Self::Failed,
        }
    }

    /// A short name for the log line.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Rejected => "rejected",
            Self::BotCheck => "bot_check",
            Self::Throttled => "throttled",
            Self::Failed => "failed",
        }
    }
}

/// The kept session's fetch, tried first.
const KEPT_FETCH: &str = "kept session's fetch";
/// The viewer's cookies, after a guest wall.
const RETRY_FETCH: &str = "signed-in retry after a guest wall";

/// The streams of `video_id` for the viewer of `headers`.
///
/// # Errors
/// The guest fetch's error when no signed-in fetch applies or it failed
/// too (the viewer sees YouTube's original refusal).
pub async fn viewer_streams<E>(
    state: &ApiState<E>,
    headers: &HeaderMap,
    video_id: &VideoId,
) -> Result<ViewerStreams, ExtractError>
where
    E: Extractor + Send + Sync + 'static,
{
    // A kept session is trusted on its own (sabr-web-4): no guest fetch
    // first, which from a flagged address only meets the bot check.
    let mut kept_error = None;
    // fix-resume-refetch: the same viewer's answer for this video from an
    // earlier request, while its links live; YouTube refused a repeat
    // request for a video the account had just fetched.
    if let Some(user) = crate::sabr_proxy::viewer_id(state, headers).await
        && let Some(streams) = crate::x_youtube_cookies::reusable_answer(state, user, video_id)
    {
        return Ok(ViewerStreams {
            streams,
            signed_in: true,
        });
    }
    if let Some(kept) = crate::x_youtube_cookies::kept_viewer_credentials(state, headers).await {
        let fetched = Box::pin(state.extractor.streams_with_credentials(video_id, &kept)).await;
        crate::x_youtube_cookies::note_signed_in(state, headers, video_id, fetched.as_ref()).await;
        match fetched {
            Ok(streams) => {
                return Ok(ViewerStreams {
                    streams,
                    signed_in: true,
                });
            }
            Err(error) => {
                signed_in_warning(video_id, KEPT_FETCH, &error);
                kept_error = Some(error);
            }
        }
    }
    let error = match Box::pin(state.extractor.streams(video_id)).await {
        Ok(streams) => {
            return Ok(ViewerStreams {
                streams,
                signed_in: false,
            });
        }
        Err(error) => error,
    };
    // fix-guest-cutoff: a guest wall, or the guest cutoff it opened; not
    // an age wall, which YouTube refuses signed in too.
    if !error.is_guest_refusal() || error.is_age_restricted() {
        return Err(error);
    }
    // fix-kept-once: the kept session already asked as the viewer; their
    // stored cookies are the same account, so a second signed-in request
    // tells nothing new. A lasting refusal of theirs is their answer.
    if let Some(answer) = kept_answer(kept_error, &error) {
        return Err(answer);
    }
    let Some(credentials) = crate::x_youtube_cookies::viewer_credentials(state, headers).await
    else {
        no_cookies_warning(video_id, &error.to_string());
        return Err(error);
    };
    let fetched = Box::pin(
        state
            .extractor
            .streams_with_credentials(video_id, &credentials),
    )
    .await;
    crate::x_youtube_cookies::note_signed_in(state, headers, video_id, fetched.as_ref()).await;
    match fetched {
        Ok(streams) => Ok(ViewerStreams {
            streams,
            signed_in: true,
        }),
        Err(retry) => {
            signed_in_warning(video_id, RETRY_FETCH, &retry);
            Err(error)
        }
    }
}

/// [`viewer_streams`] for the web watch page: a signed-in answer is also
/// left for the same viewer's manifest request, so the player loading
/// `/x/dash` right after does not ask YouTube again (decisions-f2).
///
/// # Errors
/// As [`viewer_streams`].
pub async fn watch_page_streams<E>(
    state: &ApiState<E>,
    headers: &HeaderMap,
    video_id: &VideoId,
) -> Result<ViewerStreams, ExtractError>
where
    E: Extractor + Send + Sync + 'static,
{
    let viewer = viewer_streams(state, headers, video_id).await?;
    if viewer.signed_in
        && let Some(user) = crate::sabr_proxy::viewer_id(state, headers).await
    {
        state.youtube_cookies.player_handoff.offer(
            user,
            video_id.as_str(),
            viewer.streams.clone(),
            Instant::now(),
        );
    }
    Ok(viewer)
}

/// Whether a signed-in fetch's refusal is YouTube's lasting answer for the
/// viewer (not found, or unavailable for a reason other than a wall or a
/// refusal of the address), which a retry would only repeat.
pub(crate) fn signed_in_refusal_stands(error: &ExtractError) -> bool {
    match error {
        ExtractError::NotFound => true,
        ExtractError::Unavailable { .. } => {
            !error.is_login_wall() && error.unavailable_kind() != Some(UnavailableKind::Refused)
        }
        _ => false,
    }
}

/// After a guest refusal: when the kept session already asked as the
/// viewer (`kept_error` is its failure), the error to answer, with no
/// second signed-in request; its lasting refusal (YouTube's answer for
/// them) wins over the guest's wall. `None` when no kept fetch ran.
pub(crate) fn kept_answer(
    kept_error: Option<ExtractError>,
    guest: &ExtractError,
) -> Option<ExtractError> {
    kept_error.map(|kept| {
        if signed_in_refusal_stands(&kept) {
            kept
        } else {
            guest.clone()
        }
    })
}

/// The UTC time of a log line.
fn timestamp() -> String {
    time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}

/// Logs that the signed-in fetch `path` (a short label) failed. The
/// error's text is YouTube's refusal, never a cookie.
pub(crate) fn signed_in_warning(video_id: &VideoId, path: &str, error: &ExtractError) {
    eprintln!(
        "{} WARN streams: {}: the {path} failed ({}): {error}",
        timestamp(),
        video_id.as_str(),
        SignedInAttempt::of(error).as_str()
    );
}

/// A guest wall no signed-in fetch could follow: the request carried no
/// session with usable cookies (not signed in, or no cookies saved).
fn no_cookies_warning(video_id: &VideoId, reason: &str) {
    eprintln!(
        "{} WARN streams: {}: the guest fetch hit a wall and the viewer has no usable \
         YouTube cookies, so no signed-in fetch ran: {reason}",
        timestamp(),
        video_id.as_str()
    );
}

#[cfg(test)]
#[path = "viewer_streams_tests.rs"]
mod viewer_streams_tests;
