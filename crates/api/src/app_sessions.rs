//! `/x/app/v1/sessions` (api-app-2, A2): an app signs in for a named
//! device, and the user lists and revokes the places they are signed in.
//! A token is only ever in the answer that created it.

use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Json, Response};
use axum::routing::{delete, get};
use extractor::Extractor;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::accounts;
use crate::accounts::LoginRefusal;
use crate::api_error::ApiError;
use crate::client_addr::PeerAddr;
use crate::config::ApiState;

/// The route that lists sessions and signs a device in.
pub(crate) const SESSIONS_PATH: &str = "/x/app/v1/sessions";

/// The `code` of a wrong username or password, as opposed to a missing
/// session (`login_required`).
const BAD_CREDENTIALS: &str = "bad_credentials";

/// The longest device name, in characters.
const MAX_DEVICE_NAME: usize = 64;

/// The device part of the sign-in body; the username and password are read
/// as on `/login`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DeviceBody {
    device_name: Option<String>,
}

/// One place the user is signed in.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct SessionView {
    id: Uuid,
    /// The device an app named; null for the web UI and other clients.
    device_name: Option<String>,
    created_at: i64,
    last_used_at: i64,
    expires_at: i64,
    /// Whether this is the session that asks.
    current: bool,
}

impl SessionView {
    fn new(session: db::Session, current: Uuid) -> Self {
        Self {
            current: session.id == current,
            id: session.id,
            device_name: session.device_name,
            created_at: unix_ms(session.created_at),
            last_used_at: unix_ms(session.last_used_at),
            expires_at: unix_ms(session.expires_at),
        }
    }
}

/// The answer of a sign-in: the only time the token is shown.
#[derive(Debug, Serialize)]
struct SignedIn {
    token: String,
    session: SessionView,
}

/// The answer of the list.
#[derive(Debug, Serialize)]
struct SessionList {
    sessions: Vec<SessionView>,
}

/// Unix milliseconds of `at`; out-of-range instants saturate.
fn unix_ms(at: OffsetDateTime) -> i64 {
    i64::try_from(at.unix_timestamp_nanos() / 1_000_000).unwrap_or(i64::MAX)
}

/// The usable form of a device name: trimmed, 1 to [`MAX_DEVICE_NAME`]
/// characters, no control characters.
fn device_name(raw: &str) -> Option<&str> {
    let name = raw.trim();
    let usable = !name.is_empty()
        && name.chars().count() <= MAX_DEVICE_NAME
        && !name.chars().any(char::is_control);
    usable.then_some(name)
}

/// The account database, or the 404 of an instance without accounts.
fn database<E>(state: &ApiState<E>) -> Result<&db::Db, ApiError> {
    state
        .db
        .as_ref()
        .ok_or_else(|| ApiError::not_found(accounts::NOT_ENABLED))
}

fn storage_error<T>(_error: T) -> ApiError {
    ApiError::service_unavailable("session storage failed")
}

/// `POST /x/app/v1/sessions`: signs a device in.
async fn sign_in<E>(
    State(state): State<ApiState<E>>,
    peer: PeerAddr,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let database = database(&state)?;
    let (username, password) = accounts::credentials(&body)?;
    let device = serde_json::from_slice::<DeviceBody>(&body)
        .ok()
        .and_then(|parsed| parsed.device_name);
    let Some(device) = device.as_deref().and_then(device_name) else {
        return Err(ApiError::invalid_request(
            "deviceName must be 1 to 64 characters",
        ));
    };
    let checked = accounts::check_login(&state, &peer, &headers, &username, &password).await;
    let user = match checked {
        Ok(user) => user,
        Err(LoginRefusal::Invalid) => {
            return Err(
                ApiError::unauthorized(accounts::BAD_CREDENTIALS).with_code(BAD_CREDENTIALS)
            );
        }
        Err(LoginRefusal::Limited(retry_after)) => return Ok(accounts::login_limited(retry_after)),
        Err(LoginRefusal::Failure(error)) => return Err(error),
    };
    let token = auth::new_token().map_err(storage_error)?;
    let session = database
        .create_device_session(
            user.id,
            &token.hash,
            device,
            state.accounts.session_ttl_secs,
        )
        .await
        .map_err(storage_error)?;
    // Enforce the per-user session cap; a failure must not break signing in.
    if let Err(error) = database.delete_user_sessions_beyond_cap(user.id).await {
        accounts::storage_warning("enforcing the session cap", &error);
    }
    let current = session.id;
    let answer = SignedIn {
        token: token.token,
        session: SessionView::new(session, current),
    };
    Ok((StatusCode::CREATED, Json(answer)).into_response())
}

/// `GET /x/app/v1/sessions`: where the user is signed in.
async fn list<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
) -> Result<Json<SessionList>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let (user, current) = accounts::authenticate_session(&state, &headers).await?;
    let sessions = database(&state)?
        .list_sessions(user.id)
        .await
        .map_err(storage_error)?
        .into_iter()
        .map(|session| SessionView::new(session, current.id))
        .collect();
    Ok(Json(SessionList { sessions }))
}

/// `DELETE /x/app/v1/sessions/{id}`: signs one of the user's sessions out,
/// also the one that asks.
async fn revoke<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let (user, _session) = accounts::authenticate_session(&state, &headers).await?;
    let missing = || ApiError::not_found("no such session");
    let id = Uuid::parse_str(&id).map_err(|_| missing())?;
    let removed = database(&state)?
        .delete_user_session(user.id, id)
        .await
        .map_err(storage_error)?;
    crate::session_memo::forget();
    if removed {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(missing())
    }
}

/// The device-session routes.
pub(crate) fn session_routes<E>() -> Router<ApiState<E>>
where
    E: Extractor + Send + Sync + 'static,
{
    Router::new()
        .route(SESSIONS_PATH, get(list::<E>).post(sign_in::<E>))
        .route("/x/app/v1/sessions/{id}", delete(revoke::<E>))
}

#[cfg(test)]
#[path = "app_sessions_tests.rs"]
mod app_sessions_tests;
