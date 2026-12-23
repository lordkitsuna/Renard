//! Per-user API keys: the `/x/api-keys` management routes (create once,
//! list, revoke) and the key minting shared with the web UI. Keys are
//! long-lived `Authorization: Key <key>` credentials; only their sha256
//! and an eight-character display prefix are stored.

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Json, Response};
use extractor::Extractor;
use serde::Deserialize;
use serde::Serialize;
use serde_json::json;

use crate::accounts::authenticate_session;
use crate::api_error::ApiError;
use crate::config::ApiState;

/// The fixed prefix of every API key, so keys are recognisable.
const KEY_PREFIX: &str = "rpk_";
/// How many leading characters of a key are stored and shown.
const DISPLAY_PREFIX_LEN: usize = 8;
/// The longest allowed display name of a key.
const MAX_NAME_LEN: usize = 64;
/// How many keys a single user may keep.
const MAX_KEYS_PER_USER: i64 = 20;
/// The 400 body text for a malformed request.
const INVALID_REQUEST: &str = "Invalid request sent.";
/// The 404 body text when accounts are not enabled.
const NOT_ENABLED: &str = "Accounts are not enabled on this instance.";
/// The 409 body text beyond the per-user key cap.
const TOO_MANY_KEYS: &str = "Too many API keys.";
/// The 404 body text for an unknown key id.
const KEY_NOT_FOUND: &str = "API key not found.";

/// A freshly minted API key: the secret plus what gets stored for it.
pub struct NewApiKey {
    /// The full key, for the client. It is shown exactly once.
    pub key: String,
    /// sha256 of the key: what is stored.
    pub hash: Vec<u8>,
    /// The first characters of the key, for display.
    pub prefix: String,
}

/// Generate a new API key: the fixed prefix plus 32 OS-random bytes,
/// hex-encoded. The full key exists only here; the caller stores the
/// hash and prefix and shows the key once.
pub fn new_api_key() -> Result<NewApiKey, ApiError> {
    let token = auth::new_token().map_err(|_| ApiError::unavailable("key generation failed"))?;
    let key = format!("{KEY_PREFIX}{}", token.token);
    let prefix = key[..DISPLAY_PREFIX_LEN].to_string();
    let hash = auth::hash_token(&key);
    Ok(NewApiKey { key, hash, prefix })
}

/// One entry of `GET /x/api-keys`.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ApiKeyEntry {
    id: i64,
    name: String,
    prefix: String,
    created_at: i64,
    last_used_at: Option<i64>,
}

/// The body of `POST /x/api-keys`.
#[derive(Deserialize)]
struct CreateBody {
    name: Option<String>,
}

/// The user's API keys, newest first.
pub(crate) async fn x_list_api_keys<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
) -> Result<Json<Vec<ApiKeyEntry>>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let Some(db) = &state.db else {
        return Err(ApiError::not_found(NOT_ENABLED).user_facing());
    };
    let (user, _session) = authenticate_session(&state, &headers).await?;
    let rows = db
        .list_api_keys(user.id)
        .await
        .map_err(|_| ApiError::unavailable("API key storage failed").user_facing())?;
    let entries = rows
        .into_iter()
        .map(|row| ApiKeyEntry {
            id: row.id,
            name: row.name,
            prefix: row.prefix,
            created_at: millis(row.created_at),
            last_used_at: row.last_used_at.map(millis),
        })
        .collect();
    Ok(Json(entries))
}

/// Create an API key for the session user: the full key is in the answer
/// once, 201; beyond the per-user cap, 409.
pub(crate) async fn x_create_api_key<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    let Some(db) = &state.db else {
        return ApiError::not_found(NOT_ENABLED)
            .user_facing()
            .into_response();
    };
    let (user, _session) = match authenticate_session(&state, &headers).await {
        Ok(auth) => auth,
        Err(error) => return error.into_response(),
    };
    let parsed: CreateBody = match serde_json::from_slice(&body) {
        Ok(parsed) => parsed,
        Err(_) => {
            return ApiError::invalid_request(INVALID_REQUEST)
                .user_facing()
                .into_response();
        }
    };
    let Some(name) = parsed
        .name
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty() && name.chars().count() <= MAX_NAME_LEN)
    else {
        return ApiError::invalid_request(INVALID_REQUEST)
            .user_facing()
            .into_response();
    };
    let count = match db.count_api_keys(user.id).await {
        Ok(count) => count,
        Err(_) => {
            return ApiError::unavailable("API key storage failed")
                .user_facing()
                .into_response();
        }
    };
    if count >= MAX_KEYS_PER_USER {
        return conflict(TOO_MANY_KEYS);
    }
    let minted = match new_api_key() {
        Ok(minted) => minted,
        Err(error) => return error.into_response(),
    };
    if db
        .create_api_key(user.id, &name, &minted.hash, &minted.prefix)
        .await
        .is_err()
    {
        return ApiError::unavailable("API key storage failed")
            .user_facing()
            .into_response();
    }
    // A key just stored is valid: its requests get its own rate bucket.
    state.limits.note_valid_key(&minted.key);
    (
        StatusCode::CREATED,
        [(header::CACHE_CONTROL, "no-store")],
        Json(json!({ "key": minted.key })),
    )
        .into_response()
}

/// Revoke the session user's own key with this id; an unknown id or
/// another user's key is 404, a success is 204.
pub(crate) async fn x_revoke_api_key<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    path: Path<String>,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    let Some(db) = &state.db else {
        return ApiError::not_found(NOT_ENABLED)
            .user_facing()
            .into_response();
    };
    let (user, _session) = match authenticate_session(&state, &headers).await {
        Ok(auth) => auth,
        Err(error) => return error.into_response(),
    };
    let Ok(id) = path.parse::<i64>() else {
        return ApiError::not_found(KEY_NOT_FOUND)
            .user_facing()
            .into_response();
    };
    let revoked = match db.delete_api_key(user.id, id).await {
        Ok(revoked) => revoked,
        Err(_) => {
            return ApiError::unavailable("API key storage failed")
                .user_facing()
                .into_response();
        }
    };
    if !revoked {
        return ApiError::not_found(KEY_NOT_FOUND)
            .user_facing()
            .into_response();
    }
    StatusCode::NO_CONTENT.into_response()
}

/// The 409 answer with the shared error body shape.
fn conflict(message: &str) -> Response {
    (
        StatusCode::CONFLICT,
        Json(json!({ "error": message, "message": message })),
    )
        .into_response()
}

/// Unix milliseconds of a database timestamp.
fn millis(at: time::OffsetDateTime) -> i64 {
    (at.unix_timestamp_nanos() / 1_000_000) as i64
}

#[cfg(test)]
#[path = "api_keys_tests.rs"]
mod tests;
