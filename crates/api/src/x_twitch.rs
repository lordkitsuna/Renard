//! The Twitch follow endpoints for the web UI: paste a list of Twitch
//! logins to follow them, and unfollow any service. These rows live in the
//! same table as YouTube subscriptions but never appear on the
//! Piped-compatible endpoints, which stay YouTube-only.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use serde::{Deserialize, Serialize};

use extractor::Extractor;
use sources::SourceError;

use crate::accounts::NOT_ENABLED;
use crate::api_error::ApiError;
use crate::config::ApiState;
use crate::feed::session_user;

/// The service tag Twitch follows are stored under.
const TWITCH: &str = "twitch";

/// The largest paste accepted in one request.
const MAX_LOGINS: usize = 500;

/// The body of `POST /x/import/twitch`: the raw paste entries, each a
/// login, an @handle or a twitch.tv URL.
#[derive(Deserialize)]
pub struct TwitchImportBody {
    #[serde(default)]
    logins: Vec<String>,
}

/// The result of a Twitch import: counts plus the entries that did not
/// resolve, echoed back so the user can fix the paste.
#[derive(Debug, Default, Deserialize, Serialize)]
pub struct TwitchImportResponse {
    pub added: usize,
    pub existing: usize,
    #[serde(rename = "notFound")]
    pub not_found: Vec<String>,
}

/// Maps a source-layer failure onto the API error the client should see.
pub(crate) fn upstream_error(error: SourceError) -> ApiError {
    match error {
        SourceError::NotFound => ApiError::not_found("channel not found"),
        SourceError::Unavailable { reason } => ApiError::unavailable(reason),
        SourceError::Throttled => ApiError::throttled("Twitch is rate limiting us, try later"),
        SourceError::Other(detail) => ApiError::upstream(detail),
    }
}

/// Resolves the paste against Twitch and stores the follows, one row per
/// resolved login. Entries that fail to parse are reported back as not
/// found without any request; a Twitch outage aborts the whole import
/// before anything is stored. Shared with the web UI form handler.
pub async fn import_twitch_follows<E>(
    state: &ApiState<E>,
    db: &db::Db,
    user_id: uuid::Uuid,
    inputs: &[String],
) -> Result<TwitchImportResponse, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let resolved = state
        .twitch
        .resolve_logins(inputs)
        .await
        .map_err(|error| upstream_error(error).user_facing())?;
    let mut added = 0_usize;
    let mut existing = 0_usize;
    let mut not_found = Vec::new();
    for (input, channel) in resolved {
        let Some(channel) = channel else {
            not_found.push(input);
            continue;
        };
        let handle = channel
            .login_or_handle
            .clone()
            .unwrap_or_else(|| channel.id.clone());
        let name = channel.name.clone().unwrap_or_else(|| handle.clone());
        let inserted = db
            .subscribe_twitch(user_id, &channel.id, &name, &handle)
            .await
            .map_err(|_| ApiError::unavailable("subscription storage failed").user_facing())?;
        if inserted {
            added += 1;
        } else {
            existing += 1;
        }
    }
    Ok(TwitchImportResponse {
        added,
        existing,
        not_found,
    })
}

/// `POST /x/import/twitch`: follow every Twitch channel in the pasted list.
pub(crate) async fn x_import_twitch<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    Json(body): Json<TwitchImportBody>,
) -> Result<Json<TwitchImportResponse>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let Some(db) = &state.db else {
        return Err(ApiError::not_found(NOT_ENABLED).user_facing());
    };
    let user = session_user(&state, None, &headers).await?;
    if body.logins.len() > MAX_LOGINS {
        return Err(
            ApiError::invalid_request(format!("at most {MAX_LOGINS} logins per request"))
                .user_facing(),
        );
    }
    let result = import_twitch_follows(&state, db, user.id, &body.logins).await?;
    Ok(Json(result))
}

/// `DELETE /x/subscriptions/{service}/{id}`: unfollow a channel of any
/// service. Idempotent: an unknown pair answers 204 as well.
pub(crate) async fn x_delete_subscription<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    Path((service, id)): Path<(String, String)>,
) -> Result<axum::http::StatusCode, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let Some(db) = &state.db else {
        return Err(ApiError::not_found(NOT_ENABLED).user_facing());
    };
    if service != "youtube" && service != TWITCH {
        return Err(ApiError::invalid_request("service must be youtube or twitch").user_facing());
    }
    if id.is_empty() {
        return Err(ApiError::invalid_request("channel id must not be empty").user_facing());
    }
    let user = session_user(&state, None, &headers).await?;
    db.unsubscribe(user.id, &service, &id)
        .await
        .map(|_| axum::http::StatusCode::NO_CONTENT)
        .map_err(|_| ApiError::unavailable("subscription storage failed").user_facing())
}
