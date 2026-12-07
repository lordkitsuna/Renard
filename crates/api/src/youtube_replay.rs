//! YouTube chat replay (12-07): `GET /x/chat/youtube/replay/{videoId}`
//! with `?offset=<seconds>` or `?cursor=<opaque>` answers one page of a
//! finished stream's chat as `{"messages": [{offsetSeconds, ...camelCase
//! ChatMessage}], "nextCursor"}` — the shape of the Twitch VOD chat route,
//! so the web chat panel's replay mode reads both. Pages are windows of
//! the replay; the client keys messages to drop overlaps. The replay's
//! start (found once through the innertube `next` answer) is kept a while
//! per video. Emoji images are proxied like the live route's.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse, Response};
use extractor::Extractor;
use model::chat::ChatEvent;
use serde_json::{Value, json};
use sources::{ReplayAt, ReplayStart, YoutubeChatClient, YoutubeChatError};

use crate::api_error::ApiError;
use crate::config::ApiState;

/// How long a replay's start is reused.
const START_TTL: Duration = Duration::from_secs(20 * 60);
/// Replay starts kept at once (the oldest go first).
const MAX_STARTS: usize = 256;
/// The longest cursor accepted (YouTube's tokens are a few hundred bytes).
const MAX_CURSOR_LEN: usize = 4096;
/// The latest offset asked for: 48 hours, longer than any replay.
const MAX_OFFSET_SECS: u64 = 48 * 3600;

type Starts = Mutex<HashMap<String, (Instant, ReplayStart)>>;

fn starts() -> &'static Starts {
    static STARTS: OnceLock<Starts> = OnceLock::new();
    STARTS.get_or_init(Starts::default)
}

fn client() -> Result<&'static YoutubeChatClient, ApiError> {
    static CLIENT: OnceLock<Option<YoutubeChatClient>> = OnceLock::new();
    CLIENT
        .get_or_init(|| YoutubeChatClient::new().ok())
        .as_ref()
        .ok_or_else(|| ApiError::unavailable("the chat client could not start"))
}

/// Whether `cursor` looks like a replay continuation token.
fn valid_cursor(cursor: &str) -> bool {
    !cursor.is_empty()
        && cursor.len() <= MAX_CURSOR_LEN
        && cursor
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'%' | b'='))
}

fn replay_error(error: YoutubeChatError) -> ApiError {
    match error {
        YoutubeChatError::InvalidVideoId => ApiError::invalid_request("invalid video id"),
        YoutubeChatError::NotFound
        | YoutubeChatError::NoReplay
        | YoutubeChatError::ChatDisabled
        | YoutubeChatError::NotLive
        | YoutubeChatError::MembersOnly => ApiError::not_found("no chat replay for this video"),
        YoutubeChatError::Throttled => ApiError::throttled("YouTube is rate limiting this server"),
        YoutubeChatError::Other(_) => ApiError::upstream("the chat replay could not be read"),
    }
}

/// The replay start of `video`, from the cache or found now.
async fn start_of(video: &str) -> Result<ReplayStart, ApiError> {
    let now = Instant::now();
    {
        let cache = starts().lock().unwrap_or_else(|e| e.into_inner());
        if let Some((at, start)) = cache.get(video)
            && now.duration_since(*at) < START_TTL
        {
            return Ok(start.clone());
        }
    }
    let start = client()?.replay_start(video).await.map_err(replay_error)?;
    let mut cache = starts().lock().unwrap_or_else(|e| e.into_inner());
    cache.retain(|_, (at, _)| now.duration_since(*at) < START_TTL);
    if cache.len() >= MAX_STARTS
        && let Some(oldest) = cache
            .iter()
            .min_by_key(|(_, (at, _))| *at)
            .map(|(key, _)| key.clone())
    {
        cache.remove(&oldest);
    }
    cache.insert(video.to_owned(), (now, start.clone()));
    Ok(start)
}

/// The JSON of one replay message: the message's own camelCase fields plus
/// `offsetSeconds`. Only messages are replayed.
pub(crate) fn message_json(offset_ms: u64, event: ChatEvent) -> Option<Value> {
    let ChatEvent::Message(message) = event else {
        return None;
    };
    let mut value = serde_json::to_value(message).ok()?;
    value
        .as_object_mut()?
        .insert("offsetSeconds".to_owned(), json!(offset_ms / 1000));
    Some(value)
}

/// `GET /x/chat/youtube/replay/{videoId}?offset=<s>|cursor=<c>`.
pub(crate) async fn youtube_replay<E>(
    State(state): State<ApiState<E>>,
    Path(video): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Response, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let video = model::video_id::VideoId::try_new(&video)
        .map_err(|_| ApiError::invalid_request("invalid video id"))?
        .as_str()
        .to_owned();
    let cursor = query.get("cursor").map(String::as_str);
    if cursor.is_some_and(|cursor| !valid_cursor(cursor)) {
        return Err(ApiError::invalid_request("invalid cursor"));
    }
    let offset = match query.get("offset") {
        Some(raw) => raw
            .parse::<u64>()
            .map_err(|_| ApiError::invalid_request("invalid offset"))?
            .min(MAX_OFFSET_SECS),
        None => 0,
    };
    let start = start_of(&video).await?;
    let at = match cursor {
        Some(cursor) => ReplayAt::Cursor(cursor),
        None => ReplayAt::Offset(offset * 1000),
    };
    let page = client()?
        .replay_page(&start, at)
        .await
        .map_err(replay_error)?;
    let base = state.public_url_proxy_base.as_str();
    let secret = state.hash_secret.as_deref();
    let messages: Vec<Value> = page
        .items
        .into_iter()
        .filter_map(|(offset, event)| {
            message_json(offset, crate::x_chat::proxy_emotes(event, base, secret))
        })
        .collect();
    let mut response =
        Json(json!({ "messages": messages, "nextCursor": page.next })).into_response();
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=60"),
    );
    Ok(response)
}

#[cfg(test)]
#[path = "youtube_replay_tests.rs"]
mod tests;
