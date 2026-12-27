//! Errors returned by [`Extractor`] implementations.

use std::sync::Arc;

use rustypipe::error::{Error, ExtractionError, UnavailabilityReason};
use thiserror::Error;

/// A failure to fetch or convert stream metadata.
///
/// Clonable so that results (and errors) can be shared across concurrent
/// callers; the non-`Clone` rustypipe error is kept behind an [`Arc`].
#[derive(Debug, Clone, Error)]
pub enum ExtractError {
    /// The video does not exist (deleted, censored or invalid ID).
    #[error("video not found")]
    NotFound,

    /// The video exists but cannot be played (private, age-restricted, ...).
    #[error("video unavailable: {reason}")]
    Unavailable {
        /// Upstream explanation of why the video is unavailable.
        reason: String,
        /// YouTube's reason, as far as it is known.
        kind: UnavailableKind,
    },

    /// A search next-page token is not a valid continuation.
    #[error("invalid search next-page token")]
    BadNextPage,

    /// A channel tab data field is not a valid tab token.
    #[error("invalid tab data")]
    BadTabData,

    /// YouTube is throttling the server (rate limit, bot check or ban).
    #[error("YouTube is rate limiting this server; try again later")]
    Throttled,

    /// The optional botguard sidecar failed (missing binary, crash, bad
    /// output or timeout). SABR degrades to the no-token path with this.
    #[error("botguard: {reason}")]
    Botguard {
        /// What went wrong, without any token material.
        reason: String,
    },

    /// This extractor cannot fetch as a signed-in user
    /// ([`crate::Extractor::streams_with_credentials`] not implemented).
    #[error("this extractor cannot use account credentials")]
    CredentialsUnsupported,

    /// YouTube did not accept the user's account credentials (logged out,
    /// expired or invalid cookie). Never counted as throttling.
    #[error("YouTube did not accept the account credentials")]
    CredentialsRejected,

    /// Any other failure (network, HTTP status, deobfuscation, ...).
    #[error(transparent)]
    Upstream(#[from] Arc<rustypipe::error::Error>),
}

/// Why YouTube refused to play a video, as far as its answer says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnavailableKind {
    /// Age-restricted: Renard cannot play these, even signed in.
    AgeRestricted,
    /// Only for channel members.
    MembersOnly,
    /// Made private by the uploader.
    Private,
    /// Deleted, terminated or removed for a policy violation.
    Removed,
    /// Not available in the server's country.
    GeoBlocked,
    /// A live stream that is not live.
    Offline,
    /// YouTube refused this server's address for now (its "confirm you're
    /// not a bot" check, a captcha, "try again later"): nothing lasting
    /// about the video (fix-guest-cutoff).
    Refused,
    /// Anything else: says nothing lasting about the video.
    Other,
}

impl UnavailableKind {
    /// The kind for one of rustypipe's reasons.
    fn from_reason(reason: &UnavailabilityReason) -> Self {
        match reason {
            UnavailabilityReason::AgeRestricted => Self::AgeRestricted,
            UnavailabilityReason::MembersOnly => Self::MembersOnly,
            UnavailabilityReason::Private => Self::Private,
            UnavailabilityReason::Deleted => Self::Removed,
            UnavailabilityReason::Geoblocked => Self::GeoBlocked,
            UnavailabilityReason::OfflineLivestream => Self::Offline,
            UnavailabilityReason::IpBan
            | UnavailabilityReason::Captcha
            | UnavailabilityReason::TryAgain => Self::Refused,
            _ => Self::Other,
        }
    }
}

impl ExtractError {
    /// An [`ExtractError::Unavailable`] whose kind is not known.
    pub fn unavailable(reason: impl Into<String>) -> Self {
        Self::Unavailable {
            reason: reason.into(),
            kind: UnavailableKind::Other,
        }
    }

    /// Why the video cannot be played, for an unavailable or missing
    /// video: YouTube's own reason, else read from its text. `None` for
    /// every other error (network, throttling, ...).
    #[must_use]
    pub fn unavailable_kind(&self) -> Option<UnavailableKind> {
        match self {
            Self::NotFound => Some(UnavailableKind::Removed),
            Self::Unavailable { .. } if self.is_age_restricted() => {
                Some(UnavailableKind::AgeRestricted)
            }
            Self::Unavailable { .. } if self.is_members_only() => {
                Some(UnavailableKind::MembersOnly)
            }
            Self::Unavailable { kind, .. } => Some(*kind),
            _ => None,
        }
    }

    /// Whether the video is for channel members only.
    #[must_use]
    pub fn is_members_only(&self) -> bool {
        let Self::Unavailable { reason, kind } = self else {
            return false;
        };
        if *kind == UnavailableKind::MembersOnly {
            return true;
        }
        let reason = reason.to_lowercase();
        MEMBERS_MARKERS.iter().any(|marker| reason.contains(marker))
    }

    /// Whether YouTube showed its "confirm you're not a bot" check: a
    /// refusal of this server's address for now, not of the video.
    #[must_use]
    pub fn is_bot_check(&self) -> bool {
        let Self::Unavailable { reason, .. } = self else {
            return false;
        };
        reason.to_lowercase().contains("not a bot")
    }

    /// Whether YouTube refused this as a guest: a sign-in, bot-check or
    /// age wall that the user's own login may pass (yt-auth-4). Read from
    /// YouTube's unavailability text, the only form this error keeps.
    #[must_use]
    pub fn is_login_wall(&self) -> bool {
        let Self::Unavailable { reason, .. } = self else {
            return false;
        };
        let reason = reason.to_lowercase();
        LOGIN_WALL_MARKERS
            .iter()
            .any(|marker| reason.contains(marker))
    }

    /// Whether a viewer's own YouTube login may get past this guest
    /// refusal, so a signed-in retry is worth one request: a guest wall
    /// ([`ExtractError::is_login_wall`], age walls included), or the rate
    /// layer's cutoff (fix-guest-cutoff: a bot check opens it for guest
    /// fetches only; when the whole cutoff is open, the retry fails just as
    /// fast, without a request).
    #[must_use]
    pub fn is_guest_refusal(&self) -> bool {
        matches!(self, Self::Throttled) || self.is_login_wall()
    }

    /// Whether YouTube refused this as age-restricted. Renard cannot
    /// play these even signed in (YouTube refuses the SABR stream; see
    /// PLAN.md, Known gaps), so callers show a clear message instead of a
    /// generic failure.
    #[must_use]
    pub fn is_age_restricted(&self) -> bool {
        let Self::Unavailable { reason, kind } = self else {
            return false;
        };
        if *kind == UnavailableKind::AgeRestricted {
            return true;
        }
        let reason = reason.to_lowercase();
        AGE_MARKERS.iter().any(|marker| reason.contains(marker))
    }
}

/// Phrases of YouTube's guest refusals (whole phrases: a bare "age" would
/// match "page", a bare "bot" would match "both").
const LOGIN_WALL_MARKERS: [&str; 8] = [
    "sign in",
    "log in",
    "login",
    "not a bot",
    "confirm your age",
    "age-restricted",
    "age restricted",
    "inappropriate for some users",
];

/// Phrases of YouTube's age refusals (a subset of the login-wall phrases).
const AGE_MARKERS: [&str; 4] = [
    "confirm your age",
    "age-restricted",
    "age restricted",
    "inappropriate for some users",
];

/// Phrases of YouTube's members-only refusals.
const MEMBERS_MARKERS: [&str; 3] = [
    "members-only",
    "join this channel",
    "available to this channel's members",
];

/// Maps a rustypipe [`Error`] onto an [`ExtractError`].
pub(crate) fn map_error(error: Error) -> ExtractError {
    match error {
        Error::Extraction(extraction) => match extraction {
            ExtractionError::NotFound { .. } => ExtractError::NotFound,
            ExtractionError::Unavailable { reason, msg } => ExtractError::Unavailable {
                kind: UnavailableKind::from_reason(&reason),
                reason: msg,
            },
            other => ExtractError::Upstream(Arc::new(Error::Extraction(other))),
        },
        other => ExtractError::Upstream(Arc::new(other)),
    }
}

/// Maps an error of rustypipe's `resolve_url` (a channel name or handle, a
/// clip id): "there is nothing behind this" is [`ExtractError::NotFound`];
/// everything else (throttling, network, a bot check) maps like any other
/// call, so the rate layer and the stale caches see it (fix-resolve-errors:
/// every failure used to become `NotFound`, so a throttled `/@handle`
/// answered 404 and never reached the breaker).
pub(crate) fn map_resolve_error(error: Error) -> ExtractError {
    match error {
        Error::Other(_)
        | Error::HttpStatus(400 | 404, _)
        | Error::Extraction(
            ExtractionError::NotFound { .. }
            | ExtractionError::BadRequest(_)
            | ExtractionError::InvalidData(_)
            | ExtractionError::WrongResult(_),
        ) => ExtractError::NotFound,
        other => map_error(other),
    }
}

#[cfg(test)]
#[path = "extract_error_tests.rs"]
mod tests;
