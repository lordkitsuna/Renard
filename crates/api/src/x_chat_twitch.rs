//! Twitch chat sending: the `/x/` endpoints that link a viewer's own Twitch
//! account through the OAuth device-code flow and send a chat message to a
//! channel as that viewer.
//!
//! Sign-in: `POST /x/twitch/link/start` asks the sender for a device code and
//! returns the short user code plus the verification URI. The viewer opens it
//! and types the code. Twitch calls nothing back, so the page polls
//! `GET /x/twitch/link/{linkId}`: that poll is what notices the
//! authorisation — the sender exchanges the device code and persists the
//! encrypted row — and the same poll reports `linked`.
//!
//! Sending: `POST /x/chat/twitch/{login}/send` validates the text and the
//! caller's own send rate, then hands off to the sender. `GET
//! /x/twitch/account` reports the link; `DELETE /x/twitch/account` drops it.
//!
//! The seam is the [`TwitchChatSend`] trait: everything above it (auth,
//! validation, link bookkeeping, limits, status mapping) is local logic; the
//! trait hides reqwest, the database and the token format, so each piece is
//! testable on its own. The production adapter is
//! [`crate::twitch_chat_send::TwitchChatSender`].

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::Json;
use axum::Router;
use axum::extract::{Path, Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use extractor::Extractor;
use serde::{Deserialize, Serialize};

use crate::accounts::{NOT_ENABLED, authenticate_session, key_from_headers};
use crate::api_error::ApiError;
use crate::config::ApiState;

/// How long a pending device-code link lives at most, even when Twitch's own
/// device code would stay valid longer.
pub const PENDING_LINK_TTL_SECS: u64 = 900;

/// A viewer may have one pending link at a time: starting again replaces the
/// old one, so a stray reload cannot stack secrets in memory.
pub const MAX_PENDING_PER_USER: usize = 1;

/// A hard cap on pending links across all viewers.
pub const MAX_PENDING_TOTAL: usize = 512;

/// Twitch's chat message length limit.
pub const MAX_MESSAGE_CHARS: usize = 500;

/// Twitch's limit for verified accounts; the same today, kept separate
/// because Twitch has historically raised one of the two.
pub const MAX_MESSAGE_CHARS_VERIFIED: usize = 500;

/// Where a pending device-code link stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkStatus {
    /// Still waiting for the viewer to authorise.
    Pending,
    /// Twitch asked to slow down: poll again after this interval.
    SlowDown {
        /// The new, longer interval.
        interval: Duration,
    },
    /// The device code expired before anyone authorised.
    Expired,
    /// The viewer denied, or the exchange or storage failed for good.
    Failed,
    /// Authorised, and the row is stored.
    Linked {
        /// The Twitch login that was linked.
        login: String,
    },
}

/// What `send` ended up doing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendOutcome {
    /// Twitch accepted the message.
    Sent,
    /// Twitch accepted the request but dropped the message; `categories` are
    /// Twitch's own drop reasons, forwarded verbatim.
    Dropped {
        /// The drop categories.
        categories: Vec<String>,
    },
    /// The stored token no longer works and refreshing did not help: the
    /// viewer must link again.
    RelinkRequired,
    /// Twitch refused the request (missing scope, moderation, cooldown).
    TwitchRefused,
    /// Twitch is rate limiting sends from this account.
    RateLimited,
    /// The channel login does not name a channel.
    UnknownChannel,
    /// Twitch or the network failed; trying again later may work.
    Upstream,
}

/// A device-code start, as the trait reports one.
#[derive(Debug, Clone)]
pub struct DeviceStart {
    /// The short code the viewer types at the verification URI.
    pub user_code: String,
    /// Where to type it.
    pub verification_uri: String,
    /// How long the code is valid.
    pub expires_in: Duration,
    /// The poll interval Twitch asked for.
    pub interval: Duration,
    /// The device code: a server-side secret, never sent to a browser.
    pub device_code: String,
}

/// Why a link could not start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkStartError {
    /// Twitch could not be reached or refused the start.
    Upstream,
}

/// A boxed future of the sender seam, so the trait stays object-safe and
/// [`ApiState`] can hold `Arc<dyn TwitchChatSend>` (the repo's seam style,
/// like [`crate::vod_chat::VodChatSource`]).
pub type ChatSendFuture<T> = Pin<Box<dyn Future<Output = T> + Send + 'static>>;

/// The Twitch side of chat sending.
pub trait TwitchChatSend: Send + Sync + 'static {
    /// Begins a device-code sign-in.
    fn start_device(&self) -> ChatSendFuture<Result<DeviceStart, LinkStartError>>;

    /// Advances one pending link. This is the only thing that notices the
    /// authorisation; on [`LinkStatus::Linked`] the row is already stored.
    fn poll_link(&self, user_id: uuid::Uuid, device_code: &str) -> ChatSendFuture<LinkStatus>;

    /// The caller's linked account, for `GET /x/twitch/account`.
    fn account(&self, user_id: uuid::Uuid) -> ChatSendFuture<Option<TwitchAccountView>>;

    /// Revokes and removes the caller's link. `false` when there was none.
    fn unlink(&self, user_id: uuid::Uuid) -> ChatSendFuture<bool>;

    /// Sends `text` to the channel `login` as the caller.
    fn send(&self, user_id: uuid::Uuid, login: &str, text: &str) -> ChatSendFuture<SendOutcome>;
}

/// One linked account, as reported to the browser.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TwitchAccountView {
    /// Their Twitch login.
    pub login: String,
    /// Their Twitch display name.
    pub display_name: String,
    /// The scopes that were granted, space-joined as Twitch spells them.
    pub scopes: String,
    /// When the stored access token stops being valid.
    pub expires_at: time::OffsetDateTime,
}

/// A pending device-code link.
struct PendingLink {
    user_id: uuid::Uuid,
    device_code: String,
    /// Not before this instant: the earliest the next poll may go upstream.
    next_poll: Instant,
    /// The interval Twitch last asked for, echoed back to the page.
    interval: Duration,
    /// When the link is dropped.
    expires_at: Instant,
}

/// The server's pending device-code links.
#[derive(Clone, Default)]
pub struct TwitchLinkStore {
    inner: Arc<Mutex<HashMap<String, PendingLink>>>,
}

/// One poll step's decision, before anything goes upstream.
#[derive(Debug, PartialEq, Eq)]
pub enum PollStep {
    /// Unknown, expired, or owned by someone else: report 404.
    Gone,
    /// Too early: report pending, retry after this many milliseconds.
    TooEarly {
        /// The `Retry-After` to send.
        retry_after_ms: u64,
        /// The interval to echo for the next poll.
        interval: Duration,
    },
    /// Go upstream now.
    Due {
        /// The link's owner.
        user_id: uuid::Uuid,
        /// The device code to advance.
        device_code: String,
        /// The interval in force.
        interval: Duration,
    },
}

/// What to do with a link after a poll.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AfterPoll {
    /// Keep it, with a new interval.
    Continue {
        /// The interval from now on.
        interval: Duration,
    },
    /// Forget it: it linked, expired or failed.
    Drop,
}

impl TwitchLinkStore {
    /// An empty store.
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of live links.
    pub fn len(&self) -> usize {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).len()
    }

    /// Whether there are none.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Registers a pending link, dropping any stale links and the caller's
    /// own earlier one. `false` when the store is full.
    pub fn insert(
        &self,
        link_id: String,
        user_id: uuid::Uuid,
        device_code: String,
        interval: Duration,
        expires_in: Duration,
        now: Instant,
    ) -> bool {
        let mut store = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        store.retain(|_, link| link.expires_at > now);
        let mine = store
            .iter()
            .filter(|(_, link)| link.user_id == user_id)
            .count();
        if mine >= MAX_PENDING_PER_USER {
            store.retain(|_, link| link.user_id != user_id);
        }
        if store.len() >= MAX_PENDING_TOTAL {
            return false;
        }
        store.insert(
            link_id,
            PendingLink {
                user_id,
                device_code,
                next_poll: now + interval,
                interval,
                expires_at: now + expires_in,
            },
        );
        true
    }

    /// Decides whether this poll may go upstream, and moves the next-poll
    /// deadline forward when it may. Sweeps stale links on the way. A link
    /// owned by another user is `Gone`, never reported as someone else's.
    pub fn step(&self, link_id: &str, caller: uuid::Uuid, now: Instant) -> PollStep {
        let mut store = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        store.retain(|_, link| link.expires_at > now);
        let Some(link) = store.get_mut(link_id) else {
            return PollStep::Gone;
        };
        if link.user_id != caller {
            return PollStep::Gone;
        }
        if now < link.next_poll {
            return PollStep::TooEarly {
                retry_after_ms: (link.next_poll - now).as_millis().max(1) as u64,
                interval: link.interval,
            };
        }
        let due = PollStep::Due {
            user_id: link.user_id,
            device_code: link.device_code.clone(),
            interval: link.interval,
        };
        link.next_poll = now + link.interval;
        due
    }

    /// Applies the outcome of a poll.
    pub fn after_poll(&self, link_id: &str, action: AfterPoll, now: Instant) {
        let mut store = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        match action {
            AfterPoll::Drop => {
                store.remove(link_id);
            }
            AfterPoll::Continue { interval } => {
                if let Some(link) = store.get_mut(link_id) {
                    link.interval = interval;
                    link.next_poll = now + interval;
                }
            }
        }
    }
}

/// Body of `POST /x/chat/twitch/{login}/send`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SendRequest {
    text: String,
}

/// What the page learns about a pending link on each poll.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct LinkView<'a> {
    status: &'a str,
    /// Seconds to wait before polling again.
    interval: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    login: Option<&'a str>,
}

/// Rejects chat text a viewer did not carefully type: blank, over the length
/// limit, or containing control characters other than newlines and tabs.
/// Returns the text with outer whitespace removed.
pub fn validate_chat_text(text: &str, verified_account: bool) -> Result<String, ApiError> {
    let limit = if verified_account {
        MAX_MESSAGE_CHARS_VERIFIED
    } else {
        MAX_MESSAGE_CHARS
    };
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(ApiError::invalid_request("message must not be empty"));
    }
    if trimmed.chars().count() > limit {
        return Err(ApiError::invalid_request(format!(
            "message must be at most {limit} characters"
        )));
    }
    if trimmed
        .chars()
        .any(|c| c.is_control() && c != '\n' && c != '\r' && c != '\t')
    {
        return Err(ApiError::invalid_request(
            "message must not contain control characters",
        ));
    }
    Ok(trimmed.to_string())
}

fn is_json(content_type: Option<&axum::http::HeaderValue>) -> bool {
    content_type
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| {
            value
                .split(';')
                .next()
                .unwrap_or_default()
                .trim()
                .eq_ignore_ascii_case("application/json")
        })
}

/// A channel login as Twitch spells it: lowercase letters, digits and `_`,
/// between 1 and 25 characters.
pub fn valid_login(login: &str) -> bool {
    !login.is_empty()
        && login.len() <= 25
        && login
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// Session-only authentication for the chat-send routes: an instance without
/// a database does not have accounts at all, an API key is refused (sending
/// chat as a viewer must follow a real login), and the account middleware's
/// own rejection of a missing, unknown or expired session stands.
async fn caller<E>(state: &ApiState<E>, headers: &HeaderMap) -> Result<db::User, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    if state.db.is_none() {
        return Err(ApiError::not_found(NOT_ENABLED).user_facing());
    }
    if key_from_headers(headers).is_some() {
        return Err(ApiError::unauthorized("An invalid Session ID was provided.").user_facing());
    }
    let (user, _session) = authenticate_session(state, headers).await?;
    Ok(user)
}

/// `POST /x/twitch/link/start`
async fn link_start<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
) -> Result<Response, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let user = caller(&state, &headers).await?;
    let Some(send) = state.twitch_send.as_ref() else {
        return Err(disabled());
    };
    let start = send
        .start_device()
        .await
        .map_err(|_| ApiError::upstream("Twitch could not start the sign-in"))?;
    // The store is keyed by a token we draw ourselves: the page never sees
    // the device code, only this opaque id.
    let link = auth::new_token().map_err(|_| ApiError::unavailable("link generation failed"))?;
    let ttl = start
        .expires_in
        .min(Duration::from_secs(PENDING_LINK_TTL_SECS));
    let registered = state.twitch_links.insert(
        link.token.clone(),
        user.id,
        start.device_code,
        start.interval,
        ttl,
        Instant::now(),
    );
    if !registered {
        return Err(ApiError::throttled(
            "too many sign-ins are in flight right now",
        ));
    }
    let body = serde_json::json!({
        "linkId": link.token,
        "userCode": start.user_code,
        "verificationUri": start.verification_uri,
        // The page sees the server-side TTL, not Twitch's longer one.
        "expiresIn": ttl.as_secs(),
        "interval": start.interval.as_secs(),
    });
    Ok((StatusCode::OK, Json(body)).into_response())
}

/// `GET /x/twitch/link/{linkId}`
async fn link_status<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    Path(link_id): Path<String>,
) -> Result<Response, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let user = caller(&state, &headers).await?;
    let Some(send) = state.twitch_send.as_ref() else {
        return Err(disabled());
    };
    let now = Instant::now();
    match state.twitch_links.step(&link_id, user.id, now) {
        PollStep::Gone => Err(ApiError::not_found("no such sign-in link")),
        PollStep::TooEarly {
            retry_after_ms,
            interval,
        } => {
            let view = LinkView {
                status: "pending",
                interval: interval.as_secs(),
                login: None,
            };
            let mut response = (StatusCode::TOO_MANY_REQUESTS, Json(view)).into_response();
            response.headers_mut().insert(
                axum::http::header::RETRY_AFTER,
                HeaderValue::from(retry_after_ms),
            );
            Ok(response)
        }
        PollStep::Due {
            user_id,
            device_code,
            interval,
        } => {
            let status = send.poll_link(user_id, &device_code).await;
            let view = match &status {
                LinkStatus::Pending => LinkView {
                    status: "pending",
                    interval: interval.as_secs(),
                    login: None,
                },
                LinkStatus::SlowDown { interval } => LinkView {
                    status: "slow_down",
                    interval: interval.as_secs().max(1),
                    login: None,
                },
                LinkStatus::Expired => LinkView {
                    status: "expired",
                    interval: 0,
                    login: None,
                },
                LinkStatus::Failed => LinkView {
                    status: "failed",
                    interval: 0,
                    login: None,
                },
                LinkStatus::Linked { login } => LinkView {
                    status: "linked",
                    interval: 0,
                    login: Some(login),
                },
            };
            let action = match status {
                LinkStatus::Pending => AfterPoll::Continue { interval },
                LinkStatus::SlowDown { interval } => AfterPoll::Continue { interval },
                LinkStatus::Expired | LinkStatus::Failed | LinkStatus::Linked { .. } => {
                    AfterPoll::Drop
                }
            };
            state
                .twitch_links
                .after_poll(&link_id, action, Instant::now());
            Ok((StatusCode::OK, Json(view)).into_response())
        }
    }
}

/// `GET /x/twitch/account`
async fn account<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
) -> Result<Response, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let user = caller(&state, &headers).await?;
    let Some(send) = state.twitch_send.as_ref() else {
        return Err(disabled());
    };
    match send.account(user.id).await {
        Some(account) => Ok((StatusCode::OK, Json(account)).into_response()),
        None => Err(ApiError::not_found("this account is not linked to Twitch")),
    }
}

/// `DELETE /x/twitch/account`
async fn unlink<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
) -> Result<Response, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let user = caller(&state, &headers).await?;
    let Some(send) = state.twitch_send.as_ref() else {
        return Err(disabled());
    };
    if send.unlink(user.id).await {
        Ok(StatusCode::NO_CONTENT.into_response())
    } else {
        Err(ApiError::not_found("this account is not linked to Twitch"))
    }
}

/// `POST /x/chat/twitch/{login}/send`
async fn chat_send<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    Path(login): Path<String>,
    body: Request,
) -> Result<Response, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let user = caller(&state, &headers).await?;
    let Some(send) = state.twitch_send.as_ref() else {
        return Err(disabled());
    };
    if !valid_login(&login) {
        return Err(ApiError::invalid_request("invalid channel login"));
    }
    if !is_json(body.headers().get(axum::http::header::CONTENT_TYPE)) {
        return Err(ApiError::invalid_request(
            "content type must be application/json",
        ));
    }
    let bytes = axum::body::to_bytes(body.into_body(), 16 * 1024)
        .await
        .map_err(|_| ApiError::invalid_request("could not read the request body"))?;
    let parsed: SendRequest = serde_json::from_slice(&bytes)
        .map_err(|_| ApiError::invalid_request("a JSON body with a text field is required"))?;
    let text = validate_chat_text(&parsed.text, false)?;
    let now = Instant::now();
    let key = user.id.to_string();
    if let Err(retry_after) = state.send_limiter.check(&key, now) {
        return Ok(rate_limited(retry_after));
    }
    state.send_limiter.record(&key, now);
    match send.send(user.id, &login, &text).await {
        SendOutcome::Sent => Ok(StatusCode::NO_CONTENT.into_response()),
        SendOutcome::Dropped { categories } => Ok(held_by_automod(categories)),
        SendOutcome::RelinkRequired => Err(ApiError::conflict(
            StatusCode::CONFLICT,
            "the Twitch link is no longer valid, sign in again",
        )),
        SendOutcome::TwitchRefused => Err(ApiError::conflict(
            StatusCode::FORBIDDEN,
            "Twitch refused the message",
        )),
        SendOutcome::RateLimited => Ok(rate_limited(crate::send_limit::SEND_WINDOW_SECS)),
        SendOutcome::UnknownChannel => Err(ApiError::not_found("channel not found")),
        SendOutcome::Upstream => Err(ApiError::upstream("Twitch is unavailable")),
    }
}

/// AutoMod held the message: a 422 carrying Twitch's own drop categories.
fn held_by_automod(categories: Vec<String>) -> Response {
    let body = serde_json::json!({
        "error": "unprocessable",
        "message": "Twitch held the message for review",
        "dropReason": categories,
    });
    (StatusCode::UNPROCESSABLE_ENTITY, Json(body)).into_response()
}

/// Our own or Twitch's send rate, answered as a retryable 429.
fn rate_limited(retry_after_secs: u64) -> Response {
    let mut response = ApiError::conflict(
        StatusCode::TOO_MANY_REQUESTS,
        "too many messages sent, slow down",
    )
    .into_response();
    response.headers_mut().insert(
        axum::http::header::RETRY_AFTER,
        HeaderValue::from(retry_after_secs.max(1)),
    );
    response
}

fn disabled() -> ApiError {
    ApiError::service_unavailable("Twitch chat sending is not configured on this instance")
        .user_facing()
}

/// The `/x/` chat-send routes, merged into the API router next to the other
/// Twitch chat routes.
pub(crate) fn twitch_chat_send_routes<E>() -> Router<ApiState<E>>
where
    E: Extractor + Send + Sync + 'static,
{
    Router::new()
        .route("/x/twitch/link/start", post(link_start::<E>))
        .route("/x/twitch/link/{linkId}", get(link_status::<E>))
        .route("/x/twitch/account", get(account::<E>).delete(unlink::<E>))
        .route("/x/chat/twitch/{login}/send", post(chat_send::<E>))
}

#[cfg(test)]
#[path = "x_chat_twitch_tests.rs"]
mod tests;
