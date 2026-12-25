//! `/x/twitch/session` (api-app-5, G1): the user's Twitch session token for
//! ad-free viewing, for apps; the web UI has the same on its settings page
//! (`crate::twitch_sessions`). The token itself is never sent back.

use axum::Router;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::Json;
use axum::routing::get;
use extractor::Extractor;
use serde::{Deserialize, Serialize};

use crate::api_error::ApiError;
use crate::config::ApiState;
use crate::twitch_sessions::{
    TwitchSessionError, remove_twitch_session, store_twitch_session, twitch_session_status,
};
use crate::x_chat_twitch::caller;
use crate::x_youtube_cookies::unix_ms;

/// Whose token is stored; both fields are null without one.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SessionStatus {
    /// The Twitch login the token belongs to.
    login: Option<String>,
    /// Unix milliseconds.
    saved_at: Option<i64>,
}

impl From<Option<db::TwitchSession>> for SessionStatus {
    fn from(stored: Option<db::TwitchSession>) -> Self {
        Self {
            saved_at: stored.as_ref().map(|stored| unix_ms(stored.updated_at)),
            login: stored.map(|stored| stored.login),
        }
    }
}

#[derive(Deserialize)]
struct StoreBody {
    token: String,
}

impl From<TwitchSessionError> for ApiError {
    fn from(error: TwitchSessionError) -> Self {
        let message = error.message();
        match error {
            TwitchSessionError::BadInput | TwitchSessionError::Rejected => {
                Self::invalid_request(message)
            }
            TwitchSessionError::Upstream => Self::upstream(message),
            TwitchSessionError::Disabled | TwitchSessionError::Storage => {
                Self::service_unavailable(message)
            }
        }
        .user_facing()
    }
}

/// `GET /x/twitch/session`
async fn status<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
) -> Result<Json<SessionStatus>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let user = caller(&state, &headers).await?;
    let stored = twitch_session_status(&state, user.id).await?;
    Ok(Json(stored.into()))
}

/// `PUT /x/twitch/session`: `{"token": "..."}`, stored once Twitch accepts
/// it.
async fn store<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<SessionStatus>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let user = caller(&state, &headers).await?;
    let body: StoreBody =
        serde_json::from_slice(&body).map_err(|_| TwitchSessionError::BadInput)?;
    let stored = store_twitch_session(&state, user.id, &body.token).await?;
    Ok(Json(Some(stored).into()))
}

/// `DELETE /x/twitch/session`: 204, also when there was none.
async fn remove<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
) -> Result<StatusCode, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let user = caller(&state, &headers).await?;
    remove_twitch_session(&state, user.id).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) fn twitch_session_routes<E>() -> Router<ApiState<E>>
where
    E: Extractor + Send + Sync + 'static,
{
    Router::new().route(
        "/x/twitch/session",
        get(status::<E>).put(store::<E>).delete(remove::<E>),
    )
}
