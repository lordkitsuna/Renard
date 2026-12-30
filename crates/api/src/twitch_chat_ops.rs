//! Twitch chat sending as plain operations for the web UI (twitch-send-2):
//! start and advance a device-code link, read or drop the link, send one
//! message. Same seam, link store, limits and validation as the JSON routes
//! in [`crate::x_chat_twitch`], which call [`twitch_link_start`] too (their
//! poll and send keep their own copies, for their own status mapping).

use std::time::{Duration, Instant};

use uuid::Uuid;

use crate::config::ApiState;
use crate::x_chat_twitch::{
    AfterPoll, LinkStatus, PENDING_LINK_TTL_SECS, PollStep, SendOutcome, TwitchAccountView,
    validate_chat_text,
};

/// Why a Twitch chat operation did not happen. [`TwitchOpError::message`]
/// is safe to show the viewer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TwitchOpError {
    /// Chat sending is not configured on this instance.
    Disabled,
    /// Twitch could not be reached, or failed.
    Upstream,
    /// Too many sign-ins are in flight on this server.
    Busy,
    /// The sign-in expired or is unknown; start again.
    LinkGone,
    /// The message text was refused (empty, too long, control characters).
    InvalidText(String),
    /// Not a channel login.
    InvalidLogin,
    /// Too many messages; try again after this many seconds.
    RateLimited(u64),
    /// The stored link stopped working; link again.
    RelinkRequired,
    /// Twitch refused the message (scope, moderation, cooldown).
    Refused,
    /// Twitch held the message for review (AutoMod).
    Held,
    /// No such channel.
    UnknownChannel,
}

impl TwitchOpError {
    /// The viewer-facing explanation.
    #[must_use]
    pub fn message(&self) -> String {
        match self {
            Self::Disabled => "Twitch chat is not available on this instance.".to_owned(),
            Self::Upstream => {
                "Twitch is not answering right now. Try again in a minute.".to_owned()
            }
            Self::Busy => "Too many sign-ins are in progress. Try again in a minute.".to_owned(),
            Self::LinkGone => "That sign-in expired. Start again.".to_owned(),
            Self::InvalidText(reason) => format!("Not sent: {reason}."),
            Self::InvalidLogin => "That is not a Twitch channel.".to_owned(),
            Self::RateLimited(secs) => {
                format!("Slow down: you can send again in {secs} seconds.")
            }
            Self::RelinkRequired => {
                "Your Twitch link stopped working. Link your account again in Settings.".to_owned()
            }
            Self::Refused => "Twitch refused the message.".to_owned(),
            Self::Held => "Twitch held the message for review.".to_owned(),
            Self::UnknownChannel => "Twitch does not know that channel.".to_owned(),
        }
    }
}

/// A started device-code sign-in, as the viewer needs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TwitchLinkStarted {
    /// The opaque id the page polls with (never the device code).
    pub link_id: String,
    /// The short code to type at the verification URI.
    pub user_code: String,
    /// Where to type it.
    pub verification_uri: String,
    /// How long the sign-in stays open on this server.
    pub expires_in: Duration,
    /// The poll interval Twitch asked for.
    pub interval: Duration,
}

/// Where a sign-in stands after one poll.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TwitchLinkPoll {
    /// Not authorised yet; poll again after this interval.
    Pending(Duration),
    /// Linked as this Twitch login.
    Linked(String),
    /// The code expired before anyone authorised.
    Expired,
    /// The viewer denied, or the exchange failed.
    Failed,
}

fn sender<E>(
    state: &ApiState<E>,
) -> Result<&std::sync::Arc<dyn crate::x_chat_twitch::TwitchChatSend>, TwitchOpError> {
    match (&state.db, &state.twitch_send) {
        (Some(_), Some(send)) => Ok(send),
        _ => Err(TwitchOpError::Disabled),
    }
}

/// Whether this instance can link Twitch accounts and send chat.
#[must_use]
pub fn twitch_chat_send_enabled<E>(state: &ApiState<E>) -> bool {
    sender(state).is_ok()
}

/// Starts a device-code sign-in for `user` (replacing their earlier one).
///
/// # Errors
/// `Disabled`, `Upstream`, `Busy`.
pub async fn twitch_link_start<E>(
    state: &ApiState<E>,
    user: Uuid,
) -> Result<TwitchLinkStarted, TwitchOpError> {
    let send = sender(state)?;
    let start = send
        .start_device()
        .await
        .map_err(|_| TwitchOpError::Upstream)?;
    // The store is keyed by a token we draw ourselves: the page never sees
    // the device code, only this opaque id.
    let link = auth::new_token().map_err(|_| TwitchOpError::Upstream)?;
    let ttl = start
        .expires_in
        .min(Duration::from_secs(PENDING_LINK_TTL_SECS));
    let registered = state.twitch_links.insert(
        link.token.clone(),
        user,
        start.device_code,
        start.interval,
        ttl,
        Instant::now(),
    );
    if !registered {
        return Err(TwitchOpError::Busy);
    }
    Ok(TwitchLinkStarted {
        link_id: link.token,
        user_code: start.user_code,
        verification_uri: start.verification_uri,
        expires_in: ttl,
        interval: start.interval,
    })
}

/// Advances `user`'s sign-in `link_id` once. A poll before the interval
/// Twitch asked for does not go upstream and reports `Pending`.
///
/// # Errors
/// `Disabled`, `LinkGone` (unknown, expired or someone else's).
pub async fn twitch_link_poll<E>(
    state: &ApiState<E>,
    user: Uuid,
    link_id: &str,
) -> Result<TwitchLinkPoll, TwitchOpError> {
    let send = sender(state)?;
    match state.twitch_links.step(link_id, user, Instant::now()) {
        PollStep::Gone => Err(TwitchOpError::LinkGone),
        PollStep::TooEarly { interval, .. } => Ok(TwitchLinkPoll::Pending(interval)),
        PollStep::Due {
            user_id,
            device_code,
            interval,
        } => {
            let status = send.poll_link(user_id, &device_code).await;
            let (poll, action) = match status {
                LinkStatus::Pending => (
                    TwitchLinkPoll::Pending(interval),
                    AfterPoll::Continue { interval },
                ),
                LinkStatus::SlowDown { interval } => (
                    TwitchLinkPoll::Pending(interval),
                    AfterPoll::Continue { interval },
                ),
                LinkStatus::Expired => (TwitchLinkPoll::Expired, AfterPoll::Drop),
                LinkStatus::Failed => (TwitchLinkPoll::Failed, AfterPoll::Drop),
                LinkStatus::Linked { login } => (TwitchLinkPoll::Linked(login), AfterPoll::Drop),
            };
            state
                .twitch_links
                .after_poll(link_id, action, Instant::now());
            Ok(poll)
        }
    }
}

/// `user`'s linked Twitch account, if any.
///
/// # Errors
/// `Disabled`.
pub async fn twitch_linked_account<E>(
    state: &ApiState<E>,
    user: Uuid,
) -> Result<Option<TwitchAccountView>, TwitchOpError> {
    Ok(sender(state)?.account(user).await)
}

/// Revokes and removes `user`'s link; `false` when there was none.
///
/// # Errors
/// `Disabled`.
pub async fn twitch_unlink_account<E>(
    state: &ApiState<E>,
    user: Uuid,
) -> Result<bool, TwitchOpError> {
    Ok(sender(state)?.unlink(user).await)
}

/// Sends `text` to the channel `login` as `user`, within the per-user send
/// limit.
///
/// # Errors
/// Every [`TwitchOpError`] except `Busy` and `LinkGone`.
pub async fn twitch_send_chat<E>(
    state: &ApiState<E>,
    user: Uuid,
    login: &str,
    text: &str,
) -> Result<(), TwitchOpError> {
    let send = sender(state)?;
    if !crate::x_chat_twitch::valid_login(login) {
        return Err(TwitchOpError::InvalidLogin);
    }
    let text = validate_chat_text(text, false)
        .map_err(|error| TwitchOpError::InvalidText(error.message().to_owned()))?;
    let now = Instant::now();
    let key = user.to_string();
    if let Err(retry_after) = state.send_limiter.check(&key, now) {
        return Err(TwitchOpError::RateLimited(retry_after.max(1)));
    }
    state.send_limiter.record(&key, now);
    match send.send(user, login, &text).await {
        SendOutcome::Sent => Ok(()),
        SendOutcome::Dropped { .. } => Err(TwitchOpError::Held),
        SendOutcome::RelinkRequired => Err(TwitchOpError::RelinkRequired),
        SendOutcome::TwitchRefused => Err(TwitchOpError::Refused),
        SendOutcome::RateLimited => Err(TwitchOpError::RateLimited(
            crate::send_limit::SEND_WINDOW_SECS,
        )),
        SendOutcome::UnknownChannel => Err(TwitchOpError::UnknownChannel),
        SendOutcome::Upstream => Err(TwitchOpError::Upstream),
    }
}
