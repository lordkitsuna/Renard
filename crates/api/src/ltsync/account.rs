//! The /v1/account routes: register, login and account deletion. They share
//! the account rows of the Piped /register /login /user/delete routes but
//! answer with the short plain-text errors of the /v1 routes.

use axum::body::Bytes;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::response::Json;
use extractor::Extractor;
use serde::Deserialize;
use serde::Serialize;

use crate::accounts::{
    CreateAccountError, LoginRefusal, NOT_ENABLED, check_login, confirm_password, create_account,
    register_attempt, start_session,
};
use crate::client_addr::PeerAddr;
use crate::config::ApiState;
use crate::ltsync::error::{LtError, authenticated_session};

const INVALID_REQUEST: &str = "Invalid request sent.";
const REGISTRATION_DISABLED: &str = "Registration is disabled on this instance.";
const USERNAME_TAKEN: &str = "Username already taken.";
const BAD_CREDENTIALS: &str = "Invalid username or password.";
const INVALID_PASSWORD: &str = "Invalid password.";

/// The body of POST /v1/account/register and /v1/account/login.
#[derive(Deserialize)]
struct NamePasswordBody {
    name: Option<String>,
    password: Option<String>,
}

/// The body of DELETE /v1/account/delete.
#[derive(Deserialize)]
struct PasswordBody {
    password: Option<String>,
}

/// The response of register and login: the new session token.
#[derive(Serialize)]
pub(crate) struct JwtResponse {
    jwt: String,
}

/// The name and password of the body; missing, blank or unparsable fields
/// are a 400 "Invalid request sent."
fn name_password(body: &Bytes) -> Result<(String, String), LtError> {
    let parsed: NamePasswordBody =
        serde_json::from_slice(body).map_err(|_| LtError::bad_request(INVALID_REQUEST))?;
    let name = parsed
        .name
        .filter(|name| !name.trim().is_empty())
        .ok_or_else(|| LtError::bad_request(INVALID_REQUEST))?;
    let password = parsed
        .password
        .filter(|password| !password.trim().is_empty())
        .ok_or_else(|| LtError::bad_request(INVALID_REQUEST))?;
    Ok((name, password))
}

/// Register a new account and start its session. fix-login-limit: the
/// per-address register limit of /register counts here too.
pub(crate) async fn ltsync_register<E>(
    State(state): State<ApiState<E>>,
    peer: PeerAddr,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<JwtResponse>, LtError> {
    let Some(db) = state.db.as_ref() else {
        return Err(LtError::not_found(NOT_ENABLED));
    };
    if !state.accounts.registration_enabled {
        return Err(LtError::disabled(REGISTRATION_DISABLED));
    }
    register_attempt(&state, &peer, &headers).map_err(LtError::limited)?;
    let (name, password) = name_password(&body)?;
    let name = auth::validate_username(&name).map_err(LtError::bad_request)?;
    auth::validate_password(&password).map_err(LtError::bad_request)?;
    let user = match create_account(db, name, &password).await {
        Ok(user) => user,
        Err(CreateAccountError::UsernameTaken) => {
            return Err(LtError::conflict(USERNAME_TAKEN));
        }
        Err(CreateAccountError::Storage) => {
            return Err(LtError::unavailable("user storage failed"));
        }
    };
    let token = start_session(db, &user, state.accounts.session_ttl_secs)
        .await
        .map_err(LtError::from)?;
    Ok(Json(JwtResponse { jwt: token }))
}

/// Log in an account and start its session; the same error for a wrong name
/// and a wrong password. fix-login-limit: the password check is the shared
/// [`check_login`], so the per-name and per-address attempt limits of the
/// other login routes hold here too (it used to check the password itself,
/// with no limit).
pub(crate) async fn ltsync_login<E>(
    State(state): State<ApiState<E>>,
    peer: PeerAddr,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<JwtResponse>, LtError>
where
    E: Extractor + Send + Sync + 'static,
{
    let Some(db) = state.db.as_ref() else {
        return Err(LtError::not_found(NOT_ENABLED));
    };
    let (name, password) = name_password(&body)?;
    let user = match check_login(&state, &peer, &headers, &name, &password).await {
        Ok(user) => user,
        Err(LoginRefusal::Invalid) => return Err(LtError::unauthorized(BAD_CREDENTIALS)),
        Err(LoginRefusal::Limited(retry_after)) => return Err(LtError::limited(retry_after)),
        Err(LoginRefusal::Failure(error)) => return Err(error.into()),
    };
    let token = start_session(db, &user, state.accounts.session_ttl_secs)
        .await
        .map_err(LtError::from)?;
    Ok(Json(JwtResponse { jwt: token }))
}

/// Delete the account behind the request's bearer token, with its password
/// in the body.
pub(crate) async fn ltsync_delete<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<(), LtError> {
    let (db, user) = authenticated_session(&state, &headers).await?;
    let parsed: PasswordBody =
        serde_json::from_slice(&body).map_err(|_| LtError::bad_request(INVALID_REQUEST))?;
    let password = parsed
        .password
        .filter(|password| !password.trim().is_empty())
        .ok_or_else(|| LtError::bad_request(INVALID_REQUEST))?;
    match confirm_password(&state, &user, &password).await {
        Ok(true) => {}
        Ok(false) => return Err(LtError::unauthorized(INVALID_PASSWORD)),
        Err(retry_after) => return Err(LtError::limited(retry_after)),
    }
    db.delete_user(user.id)
        .await
        .map_err(|_| LtError::unavailable("user deletion failed"))?;
    crate::session_memo::forget();
    Ok(())
}
