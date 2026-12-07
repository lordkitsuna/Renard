//! Ad-free Twitch viewing (twitch-adfree-1): a user may store their own
//! Twitch session token (the web `auth-token` cookie, as streamlink uses),
//! sealed per user. Live playback requested by that user (`/x/hls/twitch/
//! {login}.m3u8` with their session) is then asked for as their Twitch
//! account: ad-free where the account has Turbo or subscribes to the
//! channel. The token is checked with Twitch before it is stored; a token
//! Twitch later refuses falls back to anonymous playback. Nothing made with
//! a user's token is cached or shared (the playlists are `no-store`).

use std::sync::Arc;

use extractor::Extractor;
use uuid::Uuid;

use crate::config::ApiState;

/// The sealing key of the stored tokens; `None` turns the feature off.
#[derive(Clone, Default)]
pub struct TwitchSessions {
    key: Option<Arc<db::TokenKey>>,
}

impl TwitchSessions {
    /// The feature with `key` (derived with
    /// [`db::TWITCH_SESSION_KEY_DOMAIN`]); `None` turns it off.
    #[must_use]
    pub fn new(key: Option<db::TokenKey>) -> Self {
        Self {
            key: key.map(Arc::new),
        }
    }

    /// The feature turned off.
    #[must_use]
    pub fn disabled() -> Self {
        Self::default()
    }

    /// Whether the feature is on (a sealing key is configured).
    #[must_use]
    pub fn enabled(&self) -> bool {
        self.key.is_some()
    }
}

/// Why a session operation did not happen. [`TwitchSessionError::message`]
/// is safe to show the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TwitchSessionError {
    /// No sealing key or no account database on this instance.
    Disabled,
    /// The pasted text holds no session token.
    BadInput,
    /// Twitch does not accept the token (expired, revoked, mistyped).
    Rejected,
    /// Twitch could not be asked; try again later.
    Upstream,
    /// The database failed.
    Storage,
}

impl TwitchSessionError {
    /// The user-facing explanation.
    #[must_use]
    pub fn message(self) -> &'static str {
        match self {
            Self::Disabled => "Ad-free Twitch viewing is not available on this instance.",
            Self::BadInput => {
                "That does not look like a Twitch session token. Paste the value of the auth-token cookie."
            }
            Self::Rejected => {
                "Twitch did not accept that token. It may have expired; copy a fresh one."
            }
            Self::Upstream => "Twitch is not answering right now. Try again in a minute.",
            Self::Storage => "The token could not be saved right now. Try again in a minute.",
        }
    }
}

/// The session token in pasted text: the bare token, an `OAuth <token>`
/// value, or a cookie line with `auth-token=<token>`; 20 to 64 ASCII
/// letters and digits.
#[must_use]
pub fn normalize_twitch_token(input: &str) -> Option<String> {
    let input = input.trim();
    let raw = match input.find("auth-token=") {
        Some(at) => input[at + "auth-token=".len()..]
            .split(';')
            .next()
            .unwrap_or(""),
        None => input
            .strip_prefix("OAuth ")
            .or_else(|| input.strip_prefix("oauth "))
            .unwrap_or(input),
    };
    let token = raw.trim().trim_matches('"');
    ((20..=64).contains(&token.len()) && token.chars().all(|c| c.is_ascii_alphanumeric()))
        .then(|| token.to_owned())
}

fn parts<E>(state: &ApiState<E>) -> Result<(&db::Db, &db::TokenKey), TwitchSessionError> {
    match (&state.db, &state.twitch_sessions.key) {
        (Some(db), Some(key)) => Ok((db, key)),
        _ => Err(TwitchSessionError::Disabled),
    }
}

/// The user's stored token status (the Twitch login and when), if any.
///
/// # Errors
/// `Disabled` / `Storage`.
pub async fn twitch_session_status<E>(
    state: &ApiState<E>,
    user: Uuid,
) -> Result<Option<db::TwitchSession>, TwitchSessionError> {
    let (db, _) = parts(state)?;
    db.twitch_session(user)
        .await
        .map_err(|_| TwitchSessionError::Storage)
}

/// Checks the pasted token with Twitch and stores it for `user`.
///
/// # Errors
/// `BadInput`, `Rejected`, `Upstream`, `Disabled`, `Storage`.
pub async fn store_twitch_session<E>(
    state: &ApiState<E>,
    user: Uuid,
    input: &str,
) -> Result<db::TwitchSession, TwitchSessionError> {
    let (db, key) = parts(state)?;
    let token = normalize_twitch_token(input).ok_or(TwitchSessionError::BadInput)?;
    let login = state
        .twitch
        .session_login(&token)
        .await
        .map_err(|_| TwitchSessionError::Upstream)?
        .ok_or(TwitchSessionError::Rejected)?;
    db.upsert_twitch_session(key, user, &token, &login)
        .await
        .map_err(|_| TwitchSessionError::Storage)
}

/// Removes the user's stored token (idempotent).
///
/// # Errors
/// `Disabled` / `Storage`.
pub async fn remove_twitch_session<E>(
    state: &ApiState<E>,
    user: Uuid,
) -> Result<(), TwitchSessionError> {
    let (db, _) = parts(state)?;
    db.delete_twitch_session(user)
        .await
        .map_err(|_| TwitchSessionError::Storage)
}

/// The token to request playback with for the viewer `user`, if they
/// stored one (and it opens).
pub(crate) async fn viewer_twitch_token<E>(
    state: &ApiState<E>,
    user: Uuid,
) -> Option<db::TwitchSessionToken>
where
    E: Extractor + Send + Sync + 'static,
{
    let (db, key) = parts(state).ok()?;
    db.twitch_session_token(key, user).await.ok().flatten()
}

#[cfg(test)]
#[path = "twitch_sessions_tests.rs"]
mod tests;
