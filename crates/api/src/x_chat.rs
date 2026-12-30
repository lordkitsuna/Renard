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

use axum::Json;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::http::header;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use extractor::Extractor;
use proxy::proxied_url;
use serde_json::{Value, json};

use crate::api_error::ApiError;
use crate::chat_hub::ChatError;
use crate::client_addr::PeerAddr;
use crate::client_slots::ClientSlot;
use crate::config::ApiState;

/// SSE keep-alive comment interval; below the usual proxy idle timeouts.
const CHAT_KEEPALIVE: Duration = Duration::from_secs(15);
/// The `Retry-After` of a client that already holds its chat streams.
const CHAT_SLOTS_RETRY_AFTER_SECS: u64 = 10;

/// One of the caller's chat-stream slots (decisions-d): a signed-in user
/// counts as the user, a guest as its address bucket (an IPv6 client as
/// its /64). `None` when the caller holds all of its slots.
async fn chat_slot<E>(
    state: &ApiState<E>,
    headers: &HeaderMap,
    peer: PeerAddr,
) -> Option<ClientSlot>
where
    E: Extractor + Send + Sync + 'static,
{
    let client = match crate::sabr_proxy::viewer_id(state, headers).await {
        Some(user) => format!("u{user}"),
        None => crate::login_limit::addr_key(
            crate::client_addr::resolve(peer.0, headers, state.limits.trust_forwarded_for()).client,
        ),
    };
    state.client_caps.chat.try_acquire(&client)
}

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
/// A caller already holding [`crate::client_slots::CHAT_STREAMS_PER_CLIENT`]
/// chat streams gets 429.
pub(crate) async fn twitch_chat_sse<E>(
    State(state): State<ApiState<E>>,
    peer: PeerAddr,
    headers: HeaderMap,
    Path(login): Path<String>,
) -> Result<Response, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let Some(slot) = chat_slot(&state, &headers, peer).await else {
        return Ok(ApiError::too_many_requests(CHAT_SLOTS_RETRY_AFTER_SECS));
    };
    let subscription = state.chat_hub.subscribe(&login).map_err(hub_error)?;
    Ok(sse_response(subscription, slot, |event| event))
}

/// `GET /x/chat/youtube/{videoId}`: a live video's YouTube chat as an event
/// stream (youtube-chat-2), shaped like the Twitch route. Emoji image URLs
/// are rewritten to proxy URLs (signed like every other proxied URL), and
/// dropped when the proxy would not serve them, so the browser never
/// loads a YouTube host. A finished stream's replay is
/// `/x/chat/youtube/replay/{videoId}` (`crate::youtube_replay`). Shares
/// the per-caller chat-stream cap with the Twitch route.
pub(crate) async fn youtube_chat_sse<E>(
    State(state): State<ApiState<E>>,
    peer: PeerAddr,
    headers: HeaderMap,
    Path(video_id): Path<String>,
) -> Result<Response, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let Some(slot) = chat_slot(&state, &headers, peer).await else {
        return Ok(ApiError::too_many_requests(CHAT_SLOTS_RETRY_AFTER_SECS));
    };
    let subscription =
        state
            .youtube_chat_hub
            .subscribe(&video_id)
            .map_err(|error| match error {
                ChatError::InvalidLogin => ApiError::invalid_request("invalid video id"),
                other => hub_error(other),
            })?;
    let base = state.public_url_proxy_base.clone();
    let secret = state.hash_secret;
    Ok(sse_response(subscription, slot, move |event| {
        proxy_emotes(event, &base, secret.as_deref())
    }))
}

/// Rewrites the emote image URLs of a message to proxy URLs; an emote
/// whose URL cannot be proxied loses it (the viewer shows its text).
pub(crate) fn proxy_emotes(
    mut event: model::chat::ChatEvent,
    proxy_base: &str,
    secret: Option<&str>,
) -> model::chat::ChatEvent {
    if let model::chat::ChatEvent::Message(message) = &mut event {
        for emote in &mut message.emotes {
            emote.url = emote
                .url
                .take()
                .filter(|url| image_proxy_serves(url))
                .and_then(|url| proxied_url(proxy_base, &url, secret));
        }
    }
    event
}

/// Whether the image proxy serves `url`: https on a YouTube image host
/// (`ggpht.com`, `ytimg.com` or a subdomain). Standard emoji arrive as
/// glyphs, so this only drops what would show as a broken image.
fn image_proxy_serves(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    ["ggpht.com", "ytimg.com"]
        .iter()
        .any(|domain| host == *domain || host.ends_with(&format!(".{domain}")))
}

/// A hub subscription as the SSE response both chat routes send: every
/// event (after `map`) as an `event: chat` frame, keep-alive pings, no
/// caching, no proxy buffering. The caller's chat slot lives as long as
/// the stream.
fn sse_response<F>(
    subscription: crate::chat_hub::Subscription,
    slot: ClientSlot,
    map: F,
) -> Response
where
    F: Fn(model::chat::ChatEvent) -> model::chat::ChatEvent + Send + Sync + 'static,
{
    let map = std::sync::Arc::new(map);
    let events =
        futures_util::stream::unfold((subscription, slot), move |(mut subscription, slot)| {
            let map = std::sync::Arc::clone(&map);
            async move {
                subscription.recv().await.map(|event| {
                    (
                        Ok::<Event, Infallible>(chat_event(map(event))),
                        (subscription, slot),
                    )
                })
            }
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
    response
}

/// `GET /x/chat/twitch/{login}/assets`: the channel's chat assets as
/// `{"badges": {"<set>/<version>": url}, "emotes": {"<code>": {"url": ...,
/// "provider": "bttv|ffz|7tv", "zeroWidth": bool}}}` (camelCase).
///
/// Every image URL is already a proxy URL (built with the state's proxy
/// base and `qhash`, like every other proxied URL this server hands out),
/// so the browser never links to a provider CDN. Providers that failed
/// simply contribute nothing; the response is still 200. Same router
/// layers (per-IP rate limit) and login validation as the SSE route.
pub(crate) async fn twitch_chat_assets<E>(
    State(state): State<ApiState<E>>,
    Path(login): Path<String>,
) -> Result<Response, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let login = crate::twitch_hls::normalize_login(&login)
        .ok_or_else(|| ApiError::invalid_request("invalid channel login"))?;
    let bundle = state.chat_assets.twitch_assets(&login).await;
    let secret = state.hash_secret.as_deref();
    let mut badges = serde_json::Map::new();
    for (key, url) in &bundle.badges {
        if let Some(proxied) = proxied_url(&state.public_url_proxy_base, url, secret) {
            badges.insert(key.clone(), Value::String(proxied));
        }
    }
    let mut emotes = serde_json::Map::new();
    for (code, asset) in &bundle.emotes {
        if let Some(proxied) = proxied_url(&state.public_url_proxy_base, &asset.url, secret) {
            emotes.insert(
                code.clone(),
                json!({
                    "url": proxied,
                    "provider": asset.provider,
                    "zeroWidth": asset.zero_width,
                }),
            );
        }
    }
    let mut response = Json(json!({ "badges": badges, "emotes": emotes })).into_response();
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("no-store"),
    );
    Ok(response)
}
