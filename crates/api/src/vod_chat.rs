//! VOD chat replay for `GET /x/chat/twitch/vod/{id}`: the source seam the
//! route calls through (so route tests inject a fake, like the assets
//! provider), a short in-memory page cache, and the handler itself.
//!
//! The response is our own camelCase shape — `{"messages": [...],
//! "nextCursor": ...}` with each message carrying `offsetSeconds` — and it
//! lives under `/x/` only: Twitch never appears in Piped-compatible routes
//! or JSON. Errors use the shared `/x/` JSON error style; upstream failures
//! are 502.

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::header;
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::json;

use crate::api_error::ApiError;
use crate::config::ApiState;

/// How long a cached page stays fresh. VOD chat never changes, so this
/// only bounds staleness of cursor bookkeeping; a short TTL keeps the cache
/// small during seek storms.
const VOD_CHAT_CACHE_TTL: Duration = Duration::from_secs(90);

/// Cache key granularity: requests whose anchor falls in the same bucket
/// share one entry. Pages overlap their neighbours (the upstream anchors a
/// window *near* the offset), and the client de-duplicates by message id,
/// so a bucket hit is a usable page even when the anchors differ a little.
const VOD_CHAT_CACHE_BUCKET_SECONDS: i64 = 60;

/// Maximum cached pages; the oldest entry is evicted when the cache is
/// full.
const VOD_CHAT_CACHE_MAX_ENTRIES: usize = 200;

/// Largest offset we accept (seconds). No Twitch VOD is longer than this;
/// it bounds what a hostile `offset` can make Twitch page for.
const VOD_CHAT_MAX_OFFSET_SECONDS: i64 = 48 * 60 * 60;

/// A boxed in-flight/completed page fetch (same shape as the chat-assets
/// provider seam).
pub type VodChatFetch = Pin<
    Box<dyn Future<Output = Result<sources::VodChatPage, sources::SourceError>> + Send + 'static>,
>;

/// The source seam [`twitch_vod_chat`] calls. Implemented by
/// [`TwitchVodChat`] in production; tests inject a fake.
pub trait VodChatSource: Send + Sync {
    /// One page of VOD chat anchored at `offset_seconds`.
    fn vod_chat(&self, vod_id: String, offset_seconds: i64) -> VodChatFetch;
}

/// Production adapter sharing the state's [`sources::TwitchSource`] behind
/// an `Arc` (same shape as `chat_assets::TwitchChatAssets`).
#[derive(Clone)]
pub struct TwitchVodChat {
    source: Arc<sources::TwitchSource>,
}

impl TwitchVodChat {
    /// Wraps a shared Twitch source.
    #[must_use]
    pub fn new(source: Arc<sources::TwitchSource>) -> Self {
        Self { source }
    }
}

impl VodChatSource for TwitchVodChat {
    fn vod_chat(&self, vod_id: String, offset_seconds: i64) -> VodChatFetch {
        let source = Arc::clone(&self.source);
        Box::pin(async move { source.vod_chat(&vod_id, offset_seconds).await })
    }
}

/// A stored page with its freshness bookkeeping.
struct CachedPage {
    page: sources::VodChatPage,
    stored_at: Instant,
    sequence: u64,
}

/// A tiny bounded page cache keyed by `(vod id, offset bucket)`.
#[derive(Clone, Default)]
pub struct VodChatCache {
    entries: Arc<Mutex<HashMap<String, CachedPage>>>,
    sequence: Arc<std::sync::atomic::AtomicU64>,
}

impl VodChatCache {
    /// An empty cache.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn key(vod_id: &str, anchor: i64) -> String {
        format!("{vod_id}:{}", anchor / VOD_CHAT_CACHE_BUCKET_SECONDS)
    }

    /// The cached page for this (id, bucket), if it is still fresh.
    fn get(&self, vod_id: &str, anchor: i64) -> Option<sources::VodChatPage> {
        let mut entries = self.entries.lock().ok()?;
        match entries.get(&Self::key(vod_id, anchor)) {
            Some(cached) if cached.stored_at.elapsed() < VOD_CHAT_CACHE_TTL => {
                Some(cached.page.clone())
            }
            Some(_) => {
                entries.remove(&Self::key(vod_id, anchor));
                None
            }
            None => None,
        }
    }

    /// Stores a page, evicting the oldest entry at the cap.
    fn put(&self, vod_id: &str, anchor: i64, page: sources::VodChatPage) {
        let Ok(mut entries) = self.entries.lock() else {
            return;
        };
        if entries.len() >= VOD_CHAT_CACHE_MAX_ENTRIES {
            let oldest = entries
                .iter()
                .min_by_key(|(_, cached)| cached.sequence)
                .map(|(key, _)| key.clone());
            if let Some(key) = oldest {
                entries.remove(&key);
            }
        }
        entries.insert(
            Self::key(vod_id, anchor),
            CachedPage {
                page,
                stored_at: Instant::now(),
                sequence: self
                    .sequence
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            },
        );
    }
}

/// Query parameters: either `offset` (seconds) or our opaque `cursor`,
/// never both meaningfully — a malformed value of either is a 400.
#[derive(Debug, Deserialize)]
pub struct VodChatQuery {
    #[serde(default)]
    pub offset: Option<i64>,
    #[serde(default)]
    pub cursor: Option<String>,
}

/// A VOD id must be all digits (the same rule the VOD playback routes use).
fn valid_vod_id(vod_id: &str) -> bool {
    !vod_id.is_empty() && vod_id.bytes().all(|byte| byte.is_ascii_digit())
}

/// Resolves `offset`/`cursor` to the anchor the page is requested at.
fn resolve_anchor(query: &VodChatQuery) -> Result<i64, ApiError> {
    let anchor = match &query.cursor {
        Some(cursor) => cursor
            .strip_prefix('o')
            .and_then(|digits| digits.parse::<i64>().ok())
            .filter(|anchor| *anchor >= 0)
            .ok_or_else(|| ApiError::invalid_request("invalid cursor"))?,
        None => query.offset.unwrap_or(0),
    };
    if !(0..=VOD_CHAT_MAX_OFFSET_SECONDS).contains(&anchor) {
        return Err(ApiError::invalid_request("offset out of range"));
    }
    Ok(anchor)
}

/// Maps a source failure onto the `/x/` error style (the live-chat import
/// in `x_twitch` words its 404 as "channel not found", so VOD chat keeps
/// its own mapping).
fn vod_upstream_error(error: sources::SourceError) -> ApiError {
    match error {
        sources::SourceError::NotFound => ApiError::not_found("vod not found"),
        sources::SourceError::Unavailable { reason } => ApiError::service_unavailable(reason),
        sources::SourceError::Throttled => {
            ApiError::throttled("Twitch is rate limiting us, try later")
        }
        sources::SourceError::Other(detail) => ApiError::upstream(detail),
    }
}

/// `GET /x/chat/twitch/vod/{id}?offset=<seconds>[&cursor=<opaque>]`: one
/// page of the VOD's chat replay, `{"messages": [{"offsetSeconds": N,
/// ...camelCase ChatMessage fields...}], "nextCursor": "..."|null}`.
/// Answers come from [`VodChatCache`] when a fresh page for the same
/// (id, offset bucket) exists; upstream failures are 502 JSON like the
/// other `/x/` routes. Same router layers (per-IP rate limit) as the live
/// chat routes; `/x/`-only, never a Piped-compatible path.
pub(crate) async fn twitch_vod_chat<E>(
    State(state): State<ApiState<E>>,
    Path(vod_id): Path<String>,
    Query(query): Query<VodChatQuery>,
) -> Result<Response, ApiError>
where
    E: extractor::Extractor + Send + Sync + 'static,
{
    if !valid_vod_id(&vod_id) {
        return Err(ApiError::invalid_request("invalid vod id"));
    }
    if query.offset.is_some() && query.cursor.is_some() {
        return Err(ApiError::invalid_request("use offset or cursor, not both"));
    }
    let anchor = resolve_anchor(&query)?;
    let page = match state.vod_chat_cache.get(&vod_id, anchor) {
        Some(page) => page,
        None => {
            let page = state
                .vod_chat
                .vod_chat(vod_id.clone(), anchor)
                .await
                .map_err(vod_upstream_error)?;
            state.vod_chat_cache.put(&vod_id, anchor, page.clone());
            page
        }
    };
    let mut response = Json(json!({
        "messages": page.comments,
        "nextCursor": page.next_cursor,
    }))
    .into_response();
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("no-store"),
    );
    Ok(response)
}
