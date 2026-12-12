//! `GET /x/live`: the user's followed Twitch channels that are live right now.
//! The state comes from the `twitch_live` table written by the live poller.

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
    let rows = db::twitch_live_for_user(db.pool(), user.id)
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
        .youtube_live_for_user(user.id)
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
    Ok(Json(serde_json::json!({ "items": items })).into_response())
}
