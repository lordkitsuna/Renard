//! `GET /x/chat/twitch/{login}`: one channel's chat as Server-Sent Events.
//!
//! The viewer receives every `ChatEvent` of the shared upstream as an SSE
//! event (`event: chat`, `data: <ChatEvent JSON>`); a `: ping` comment every
//! 15 s keeps proxies from closing the idle stream. When the client
//! disconnects the response stream drops and the `Subscription` with it, so
//! the hub's refcount stays right. Twitch chat is `/x/`-only: this route (and
//! its events) never appear in Piped-compatible paths or JSON.

use std::convert::Infallible;
use std::time::Duration;

use axum::extract::{Path, State};
use axum::http::header;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use extractor::Extractor;

use crate::api_error::ApiError;
use crate::chat_hub::ChatError;
use crate::config::ApiState;

/// SSE keep-alive comment interval; below the usual proxy idle timeouts.
const CHAT_KEEPALIVE: Duration = Duration::from_secs(15);

/// Map a hub refusal onto the shared `/x/` error style: a bad login is the
/// caller's 400, a saturated cap is a retryable 503.
fn hub_error(error: ChatError) -> ApiError {
    match error {
        ChatError::InvalidLogin => ApiError::invalid_request("invalid channel login"),
        ChatError::TooManyChannels => {
            ApiError::service_unavailable("too many watched channels, try again later")
        }
        ChatError::TooManySubscribers => {
            ApiError::service_unavailable("too many viewers on this channel, try again later")
        }
    }
}

/// One ChatEvent as an SSE frame.
fn chat_event(event: model::chat::ChatEvent) -> Event {
    // ChatEvent's JSON is our own camelCase shape; it never contains a
    // field-terminating newline that would break an SSE data line.
    Event::default()
        .event("chat")
        .json_data(event)
        .expect("ChatEvent always serializes")
}

/// `GET /x/chat/twitch/{login}`: the channel's chat as an event stream.
/// Shares the hub's single upstream connection with the channel's other
/// viewers; same router layers (per-IP rate limit) as `GET /x/live`.
pub(crate) async fn twitch_chat_sse<E>(
    State(state): State<ApiState<E>>,
    Path(login): Path<String>,
) -> Result<Response, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let subscription = state.chat_hub.subscribe(&login).map_err(hub_error)?;
    let events = futures_util::stream::unfold(subscription, |mut subscription| async move {
        subscription
            .recv()
            .await
            .map(|event| (Ok::<Event, Infallible>(chat_event(event)), subscription))
    });
    let stream =
        Sse::new(events).keep_alive(KeepAlive::new().interval(CHAT_KEEPALIVE).text("ping"));
    let mut response = stream.into_response();
    let headers = response.headers_mut();
    headers.insert(
        header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("no-store"),
    );
    // Ask nginx (and anything else buffering) to pass the stream through.
    headers.insert(
        axum::http::HeaderName::from_static("x-accel-buffering"),
        axum::http::HeaderValue::from_static("no"),
    );
    Ok(response)
}
