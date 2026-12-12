//! `GET /x/live`: the user's followed Twitch channels and subscribed YouTube
//! channels that are live right now, from the `twitch_live` and
//! `youtube_live` tables the live checks write. With `since` and `wait` it
//! is a long-poll: it answers as soon as the live set differs from the
//! version the client holds, or after `wait` seconds.

use axum::Json;
use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use extractor::Extractor;
use serde::Deserialize;

use crate::accounts::NOT_ENABLED;
use crate::api_error::ApiError;
use crate::config::ApiState;
use crate::feed::session_user;

/// The query parameters of /x/live.
#[derive(Deserialize)]
pub(crate) struct XLiveQuery {
    /// The session token; wins over the Authorization header.
    #[serde(rename = "authToken")]
    auth_token: Option<String>,
    /// The `version` of the answer the client holds (long-poll).
    since: Option<String>,
    /// Seconds to wait for a change of the live set, at most
    /// [`MAX_WAIT_SECS`]; 0 or absent answers at once.
    wait: Option<u64>,
}

/// The longest long-poll wait, under nginx's default 60 s proxy timeout.
pub const MAX_WAIT_SECS: u64 = 50;

/// The signal the live checks raise after writing live state; a waiting
/// `/x/live` request re-reads its live set on it.
static LIVE_CHANGED: std::sync::LazyLock<tokio::sync::watch::Sender<u64>> =
    std::sync::LazyLock::new(|| tokio::sync::watch::channel(0).0);

/// Tells waiting `/x/live` long-polls that live state may have changed:
/// called by the Twitch poll and the YouTube live check after each write.
pub fn notify_live_changed() {
    LIVE_CHANGED.send_modify(|round| *round = round.wrapping_add(1));
}

/// The version of a live list: which broadcasts are live, not how many watch
/// them (viewer counts change every poll and would wake every client).
fn live_version(items: &[serde_json::Value]) -> String {
    use std::hash::{Hash, Hasher};
    let mut keys: Vec<String> = items
        .iter()
        .map(|item| format!("{}:{}:{}", item["service"], item["id"], item["itemId"]))
        .collect();
    keys.sort();
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    keys.hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

/// `GET /x/live`: the followed channels that are live, busiest first.
pub(crate) async fn x_live<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    Query(params): Query<XLiveQuery>,
) -> Result<Response, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let Some(db) = &state.db else {
        return Err(ApiError::not_found(NOT_ENABLED).user_facing());
    };
    let user = session_user(&state, params.auth_token.as_deref(), &headers).await?;
    let wait = std::time::Duration::from_secs(params.wait.unwrap_or(0).min(MAX_WAIT_SECS));
    let deadline = tokio::time::Instant::now() + wait;
    // Subscribe before the first read, so a change between the read and the
    // wait is not missed.
    let mut changes = LIVE_CHANGED.subscribe();
    loop {
        let items = live_items(&state, db, user.id).await?;
        let version = live_version(&items);
        let unchanged = params.since.as_deref() == Some(version.as_str());
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if !unchanged || remaining.is_zero() {
            return Ok(
                Json(serde_json::json!({ "items": items, "version": version })).into_response(),
            );
        }
        // A timeout ends the wait with the unchanged list; a closed channel
        // cannot happen (the sender is static).
        let _changed = tokio::time::timeout(remaining, changes.changed()).await;
    }
}

/// The user's live list, busiest first.
async fn live_items<E>(
    state: &ApiState<E>,
    db: &db::Db,
    user_id: uuid::Uuid,
) -> Result<Vec<serde_json::Value>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let rows = db::twitch_live_for_user(db.pool(), user_id)
        .await
        .map_err(|_| ApiError::unavailable("live lookup failed").user_facing())?;
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|age| i64::try_from(age.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or_default();
    let proxy_base = state.public_url_proxy_base.as_str();
    let hash_secret = state.hash_secret.as_deref();
    let items = rows
        .into_iter()
        .map(|row| {
            // lib-4: preview images, avatar, game and the feed item of the
            // current broadcast.
            let thumbnails = if crate::twitch_art::usable_login(&row.login) {
                crate::twitch_art::live_thumbnails(&row.login, now_ms, proxy_base, hash_secret)
            } else {
                Vec::new()
            };
            serde_json::json!({
                "service": "twitch",
                "id": row.channel_id,
                "login": row.login,
                "name": row.name,
                "title": row.title,
                "viewers": row.viewers,
                "startedMs": row.started_ms,
                "thumbnail": crate::twitch_art::main_thumbnail(&thumbnails),
                "thumbnails": thumbnails,
                "avatar": crate::proxy_images::proxy_any_image(row.avatar_url, proxy_base, hash_secret),
                "game": row.game,
                "itemId": format!("live-{}", row.started_ms),
            })
        })
        .collect::<Vec<_>>();
    // lib-6: the user's YouTube channels that are live now, then one list,
    // busiest first.
    let youtube = db
        .youtube_live_for_user(user_id)
        .await
        .map_err(|_| ApiError::unavailable("live lookup failed").user_facing())?;
    let mut items = items;
    items.extend(youtube.into_iter().map(|row| {
        serde_json::json!({
            "service": "youtube",
            "id": row.channel_id,
            "login": serde_json::Value::Null,
            "name": row.name,
            "title": row.title,
            "viewers": row.viewers,
            "startedMs": row.started_ms,
            "thumbnail": crate::proxy_images::proxy_any_image(row.thumbnail_url, proxy_base, hash_secret),
            "thumbnails": [],
            "avatar": crate::proxy_images::proxy_any_image(row.avatar_url, proxy_base, hash_secret),
            "game": serde_json::Value::Null,
            "itemId": row.video_id,
        })
    }));
    items.sort_by_key(|item| std::cmp::Reverse(item["viewers"].as_i64().unwrap_or(0)));
    Ok(items)
}
