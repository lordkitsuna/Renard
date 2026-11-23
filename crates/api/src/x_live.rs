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
    let items = rows
        .into_iter()
        .map(|row| {
            serde_json::json!({
                "service": "twitch",
                "id": row.channel_id,
                "login": row.login,
                "name": row.name,
                "title": row.title,
                "viewers": row.viewers,
                "startedMs": row.started_ms,
            })
        })
        .collect::<Vec<_>>();
    Ok(Json(serde_json::json!({ "items": items })).into_response())
}
