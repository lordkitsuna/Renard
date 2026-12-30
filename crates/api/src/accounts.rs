//! The account routes: registration, login, logout and account deletion.
//!
//! The token travels raw in the `Authorization` header (Piped style); a
//! leading "Bearer " prefix is also accepted.

use std::net::IpAddr;
use std::time::Instant;

use axum::body::Bytes;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::http::StatusCode;
use axum::http::header;
use axum::response::IntoResponse;
use axum::response::Json;
use axum::response::Response;
use extractor::Extractor;
use serde::Deserialize;
use serde::Serialize;
use serde_json::json;

use crate::api_error::ApiError;
use crate::client_addr::{self, PeerAddr};
use crate::config::ApiState;
use crate::login_limit::{self, ADDR_LIMIT, NAME_LIMIT, REGISTER_ADDR_LIMIT, addr_key, name_key};

pub(crate) const NOT_ENABLED: &str = "Accounts are not enabled on this instance.";
const INVALID_REQUEST: &str = "Invalid request sent.";
pub(crate) const BAD_CREDENTIALS: &str = "The username or password you have entered is incorrect.";
pub(crate) const INVALID_SESSION: &str = "An invalid Session ID was provided.";
const USERNAME_TAKEN: &str = "The username you have used is already taken.";
const REGISTRATION_DISABLED: &str = "This instance has registrations disabled.";
/// The 503 text when the account database does not answer.
pub(crate) const ACCOUNTS_UNAVAILABLE: &str =
    "Accounts are temporarily unavailable. Please try again in a minute.";
/// An API key stamped as used less than this many seconds ago is not
/// stamped again (the database stamps at most once per 60 seconds).
const KEY_STAMP_SKIP_SECS: i64 = 30;

/// The JSON body of /register and /login.
#[derive(Deserialize)]
struct Credentials {
    username: Option<String>,
    password: Option<String>,
}

/// The JSON body of /user/delete.
#[derive(Deserialize)]
struct PasswordBody {
    password: Option<String>,
}

/// The response of /register and /login.
#[derive(Serialize)]
pub(crate) struct TokenResponse {
    token: String,
}

/// The response of /logout.
#[derive(Serialize)]
pub(crate) struct MessageResponse {
    pub(crate) message: String,
}

/// The response of /user/delete.
#[derive(Serialize)]
pub(crate) struct UsernameResponse {
    username: String,
}

/// The raw bearer token of the request: the `Authorization` header value,
/// with an optional case-insensitive "Bearer " prefix; `None` when the
/// header is missing, unparsable or empty.
pub(crate) fn token_from_headers(headers: &HeaderMap) -> Option<String> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let trimmed = value.trim();
    let bare_scheme = trimmed.len() == 6 && trimmed[..6].eq_ignore_ascii_case("bearer");
    let prefixed = !bare_scheme
        && trimmed.len() >= "bearer ".len()
        && trimmed[..7].eq_ignore_ascii_case("bearer ");
    let token = if bare_scheme {
        ""
    } else if prefixed {
        &trimmed[7..]
    } else {
        trimmed
    };
    let token = token.trim();
    if token.is_empty() {
        None
    } else {
        Some(token.to_string())
    }
}

/// The raw API key of the request: the `Authorization` header value with
/// a case-insensitive `Key ` prefix; `None` when the header is missing,
/// unparsable, or the key is empty.
pub(crate) fn key_from_headers(headers: &HeaderMap) -> Option<&str> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let trimmed = value.trim();
    if trimmed.len() <= 4 || !trimmed[..4].eq_ignore_ascii_case("key ") {
        return None;
    }
    let key = trimmed[4..].trim();
    (!key.is_empty()).then_some(key)
}

/// The credentials of a request body; missing, blank or unparsable fields
/// are a 400 "Invalid request sent."
pub(crate) fn credentials(body: &Bytes) -> Result<(String, String), ApiError> {
    let parsed: Credentials = serde_json::from_slice(body)
        .map_err(|_| ApiError::invalid_request(INVALID_REQUEST).user_facing())?;
    let username = parsed
        .username
        .filter(|name| !name.trim().is_empty())
        .ok_or_else(|| ApiError::invalid_request(INVALID_REQUEST).user_facing())?;
    let password = parsed
        .password
        .filter(|password| !password.trim().is_empty())
        .ok_or_else(|| ApiError::invalid_request(INVALID_REQUEST).user_facing())?;
    Ok((username, password))
}

/// The 429 answer of a rate-limited login or register attempt.
pub(crate) fn login_limited(retry_after: u64) -> Response {
    let message = "Too many login attempts. Try again later.";
    let body = Json(json!({"error": message, "message": message}));
    (
        StatusCode::TOO_MANY_REQUESTS,
        [(header::RETRY_AFTER, retry_after.to_string())],
        body,
    )
        .into_response()
}

/// The key of a register attempt from the resolved client address:
/// `reg:<address>` (an IPv6 client as its /64), the shared `reg:unknown`
/// bucket when the address cannot be resolved at all (apart from the login
/// bucket of such clients, so failed logins never block registering and
/// back).
fn register_key(client: Option<IpAddr>) -> String {
    client.map_or_else(
        || "reg:unknown".to_string(),
        |ip| format!("reg:{}", login_limit::address_bucket(ip)),
    )
}

/// Counts one register attempt of the request's client (every attempt
/// counts, success or not); `Err(retry_after_secs)` once the address is
/// over [`REGISTER_ADDR_LIMIT`]. Shared by /register and
/// /v1/account/register.
pub(crate) fn register_attempt<E>(
    state: &ApiState<E>,
    peer: &PeerAddr,
    headers: &HeaderMap,
) -> Result<(), u64> {
    let client = client_addr::resolve(peer.0, headers, state.limits.trust_forwarded_for()).client;
    state
        .login_limiter
        .attempt(&register_key(client), REGISTER_ADDR_LIMIT, Instant::now())
}

/// What the bearer credential of a request turned out to be.
pub(crate) enum AuthSource {
    /// A normal login session.
    Session,
    /// A per-user API key sent as `Authorization: Key <key>`.
    Key,
}

/// The user behind the request's bearer credential: a login session
/// token, or an API key sent as `Authorization: Key <key>`; a missing,
/// unknown or expired credential is a 401 "An invalid Session ID was
/// provided." An accepted key's `last_used_at` is stamped (at most once
/// per minute). Endpoints that manage the account itself must use
/// [`authenticate_session`] instead.
pub(crate) async fn authenticate<E>(
    state: &ApiState<E>,
    headers: &HeaderMap,
) -> Result<(db::User, AuthSource), ApiError> {
    let Some(db) = &state.db else {
        return Err(ApiError::not_found(NOT_ENABLED).user_facing());
    };
    if let Some(key) = key_from_headers(headers) {
        let hash = auth::hash_token(key);
        let found = db
            .api_key_user_by_hash(&hash)
            .await
            .map_err(|error| lookup_failure("looking up an API key", &error))?
            .ok_or_else(|| ApiError::unauthorized(INVALID_SESSION).user_facing())?;
        state.limits.note_valid_key(key);
        // The stamp moves at most once a minute (`touch_api_key`), so a key
        // stamped well inside that minute skips the write that would change
        // nothing (the margin covers clock skew between here and the database).
        let stamped_recently = found.1.last_used_at.is_some_and(|at| {
            (time::OffsetDateTime::now_utc() - at).whole_seconds() < KEY_STAMP_SKIP_SECS
        });
        // A failed stamp must not refuse a valid key, but it is said.
        if !stamped_recently && let Err(error) = db.touch_api_key(found.1.id).await {
            storage_warning("stamping an API key as used", &error);
        }
        return Ok((found.0, AuthSource::Key));
    }
    let Some(token) = token_from_headers(headers) else {
        return Err(ApiError::unauthorized(INVALID_SESSION).user_facing());
    };
    let hash = auth::hash_token(&token);
    let session = crate::session_memo::session_user(db, &hash)
        .await
        .map_err(|error| lookup_failure("looking up a session", &error))?
        .ok_or_else(|| ApiError::unauthorized(INVALID_SESSION).user_facing())?;
    Ok((session.0, AuthSource::Session))
}

/// The user and session behind the request's bearer token, API keys
/// refused: for endpoints that manage the account itself (logout,
/// account deletion, API key management), where a long-lived key must
/// not stand in for a login session.
pub(crate) async fn authenticate_session<E>(
    state: &ApiState<E>,
    headers: &HeaderMap,
) -> Result<(db::User, db::Session), ApiError> {
    let Some(db) = &state.db else {
        return Err(ApiError::not_found(NOT_ENABLED).user_facing());
    };
    if key_from_headers(headers).is_some() {
        return Err(ApiError::unauthorized(INVALID_SESSION).user_facing());
    }
    let Some(token) = token_from_headers(headers) else {
        return Err(ApiError::unauthorized(INVALID_SESSION).user_facing());
    };
    let hash = auth::hash_token(&token);
    let session = crate::session_memo::session_user(db, &hash)
        .await
        .map_err(|error| lookup_failure("looking up a session", &error))?
        .ok_or_else(|| ApiError::unauthorized(INVALID_SESSION).user_facing())?;
    Ok(session)
}

/// The answer to a credential lookup the database failed (decisions-d):
/// logged, and a 503, never the 401 of a signed-out caller.
pub(crate) fn lookup_failure(what: &str, error: &db::DbError) -> ApiError {
    storage_warning(what, error);
    ApiError::service_unavailable(ACCOUNTS_UNAVAILABLE).user_facing()
}

/// Start a session for the user and return its bearer token.
pub(crate) async fn start_session(
    db: &db::Db,
    user: &db::User,
    ttl_secs: i64,
) -> Result<String, ApiError> {
    let token = auth::new_token()
        .map_err(|_| ApiError::unavailable("token generation failed").user_facing())?;
    db.create_session(user.id, &token.hash, ttl_secs)
        .await
        .map_err(|_| ApiError::unavailable("session storage failed").user_facing())?;
    // Enforce the per-user session cap; a failure here must not break login.
    if let Err(error) = db.delete_user_sessions_beyond_cap(user.id).await {
        storage_warning("enforcing the session cap", &error);
    }
    Ok(token.token)
}

/// Logs a database failure that the request goes on without (`what` names
/// the step). The error text is the database's, never a token.
pub(crate) fn storage_warning(what: &str, error: &db::DbError) {
    eprintln!(
        "{} WARN accounts: {what} failed: {error}",
        time::OffsetDateTime::now_utc()
            .format(&time::format_description::well_known::Rfc3339)
            .unwrap_or_default()
    );
}

/// The failure of creating an account row: the username is already taken,
/// or a server-side failure hashing or storing the user.
pub(crate) enum CreateAccountError {
    UsernameTaken,
    Storage,
}

/// Create the account row for a username and password (lowercased username,
/// hashed password) and return the new user.
pub(crate) async fn create_account(
    db: &db::Db,
    username: &str,
    password: &str,
) -> Result<db::User, CreateAccountError> {
    let name = username.to_lowercase();
    let password = password.to_string();
    let hash = tokio::task::spawn_blocking(move || auth::hash_password(&password))
        .await
        .expect("hash worker joined")
        .map_err(|_| CreateAccountError::Storage)?;
    match db.create_user(&name, &hash, false).await {
        Ok(user) => Ok(user),
        Err(db::DbError::UsernameTaken) => Err(CreateAccountError::UsernameTaken),
        Err(_) => Err(CreateAccountError::Storage),
    }
}

/// Verify a password against its stored hash, off the async runtime.
pub(crate) async fn check_password(password: &str, stored: &str) -> bool {
    let password = password.to_string();
    let stored = stored.to_string();
    tokio::task::spawn_blocking(move || auth::verify_password(&password, &stored))
        .await
        .expect("verify worker joined")
}

/// Whether `password` is the signed-in user's own, for a route that asks
/// for it again (account deletion). sec-accounts: the guess counts against
/// the account name's login limit, so a stolen session cannot try
/// passwords without end; `Err(retry_after_secs)` once the name is blocked.
/// A right password clears the name's counter.
pub(crate) async fn confirm_password<E>(
    state: &ApiState<E>,
    user: &db::User,
    password: &str,
) -> Result<bool, u64> {
    let key = name_key(&user.username);
    let limiter = &state.login_limiter;
    limiter.attempt(&key, NAME_LIMIT, Instant::now())?;
    let right = check_password(password, &user.password_hash).await;
    if right {
        limiter.clear(&key);
    }
    Ok(right)
}

/// Register a new account and start its session.
pub(crate) async fn register<E>(
    State(state): State<ApiState<E>>,
    peer: PeerAddr,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let Some(db) = &state.db else {
        return ApiError::not_found(NOT_ENABLED)
            .user_facing()
            .into_response();
    };
    if !state.accounts.registration_enabled {
        return ApiError::invalid_request(REGISTRATION_DISABLED)
            .user_facing()
            .into_response();
    }
    if let Err(retry_after) = register_attempt(&state, &peer, &headers) {
        return login_limited(retry_after);
    }
    let (username, password) = match credentials(&body) {
        Ok(credentials) => credentials,
        Err(error) => return error.into_response(),
    };
    let username = match auth::validate_username(&username) {
        Ok(username) => username,
        Err(message) => {
            return ApiError::invalid_request(message)
                .user_facing()
                .into_response();
        }
    };
    if let Err(error) =
        auth::validate_password(&password).map_err(|e| ApiError::invalid_request(e).user_facing())
    {
        return error.into_response();
    }
    let user = match create_account(db, username, &password).await {
        Ok(user) => user,
        Err(CreateAccountError::UsernameTaken) => {
            return ApiError::invalid_request(USERNAME_TAKEN)
                .user_facing()
                .into_response();
        }
        Err(CreateAccountError::Storage) => {
            return ApiError::unavailable("user storage failed")
                .user_facing()
                .into_response();
        }
    };
    let token = match start_session(db, &user, state.accounts.session_ttl_secs).await {
        Ok(token) => token,
        Err(error) => return error.into_response(),
    };
    Json(TokenResponse { token }).into_response()
}

/// The result of a login attempt, shared by the JSON /login and the web
/// /ui/login routes.
pub(crate) enum LoginOutcome {
    /// The session token of the signed-in user.
    Success(String),
    /// The username or password is wrong, existing or not.
    Invalid,
    /// The limiter blocked the attempt, with the seconds to wait.
    Limited(u64),
    /// A server-side failure, ready to answer.
    Failure(ApiError),
}

/// The shared login logic of /login and /ui/login: [`check_login`], then a
/// new session. The caller checks the database.
pub(crate) async fn perform_login<E>(
    state: &ApiState<E>,
    peer: &PeerAddr,
    headers: &HeaderMap,
    username: &str,
    password: &str,
) -> LoginOutcome
where
    E: Extractor + Send + Sync + 'static,
{
    let db = state.db.as_ref().expect("the caller checked the database");
    let user = match check_login(state, peer, headers, username, password).await {
        Ok(user) => user,
        Err(refusal) => return refusal.into(),
    };
    match start_session(db, &user, state.accounts.session_ttl_secs).await {
        Ok(token) => LoginOutcome::Success(token),
        Err(error) => LoginOutcome::Failure(error),
    }
}

/// Why a username and password did not sign in.
pub(crate) enum LoginRefusal {
    /// The username or password is wrong, existing or not.
    Invalid,
    /// The limiter blocked the attempt, with the seconds to wait.
    Limited(u64),
    /// A server-side failure, ready to answer.
    Failure(ApiError),
}

impl From<LoginRefusal> for LoginOutcome {
    fn from(refusal: LoginRefusal) -> Self {
        match refusal {
            LoginRefusal::Invalid => Self::Invalid,
            LoginRefusal::Limited(retry_after) => Self::Limited(retry_after),
            LoginRefusal::Failure(error) => Self::Failure(error),
        }
    }
}

/// The user a username and password belong to. Every route that checks a
/// password goes through here (/login, /ui/login, /x/app/v1/sessions and
/// /v1/account/login). The limiter counts the attempt before any lookup or
/// hashing, an unknown user gets a dummy verify, and a success clears the
/// name counter and gives the address its attempt back. The caller checks
/// the database.
pub(crate) async fn check_login<E>(
    state: &ApiState<E>,
    peer: &PeerAddr,
    headers: &HeaderMap,
    username: &str,
    password: &str,
) -> Result<db::User, LoginRefusal>
where
    E: Extractor + Send + Sync + 'static,
{
    let db = state.db.as_ref().expect("the caller checked the database");
    // Attempts are limited per account name and per resolved client
    // address. fix-login-limit: each is counted as it is let through, so
    // parallel guesses cannot all pass before the first failure is
    // recorded; a blocked request answers before any lookup or hashing.
    let now = Instant::now();
    let name_key = name_key(username);
    let addr_key =
        addr_key(client_addr::resolve(peer.0, headers, state.limits.trust_forwarded_for()).client);
    let limiter = &state.login_limiter;
    if let Err(retry_after) = limiter.attempt(&name_key, NAME_LIMIT, now) {
        return Err(LoginRefusal::Limited(retry_after));
    }
    if let Err(retry_after) = limiter.attempt(&addr_key, ADDR_LIMIT, now) {
        limiter.forgive(&name_key, now);
        return Err(LoginRefusal::Limited(retry_after));
    }
    let name = username.to_lowercase();
    let user = match db.user_by_username(&name).await {
        Ok(user) => user,
        Err(_) => {
            // Our own failure is no guess.
            limiter.forgive(&name_key, now);
            limiter.forgive(&addr_key, now);
            return Err(LoginRefusal::Failure(
                ApiError::unavailable("user lookup failed").user_facing(),
            ));
        }
    };
    let Some(user) = user else {
        // Keep the timing uniform with a wrong password.
        let password = password.to_owned();
        tokio::task::spawn_blocking(move || auth::dummy_verify(&password))
            .await
            .expect("verify worker joined");
        return Err(LoginRefusal::Invalid);
    };
    if !check_password(password, &user.password_hash).await {
        return Err(LoginRefusal::Invalid);
    };
    limiter.clear(&name_key);
    limiter.forgive(&addr_key, now);
    Ok(user)
}

/// Log in an account and start its session.
pub(crate) async fn login<E>(
    State(state): State<ApiState<E>>,
    peer: PeerAddr,
    headers: HeaderMap,
    body: Bytes,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    if state.db.is_none() {
        return ApiError::not_found(NOT_ENABLED)
            .user_facing()
            .into_response();
    }
    let (username, password) = match credentials(&body) {
        Ok(credentials) => credentials,
        Err(error) => return error.into_response(),
    };
    match perform_login(&state, &peer, &headers, &username, &password).await {
        LoginOutcome::Success(token) => Json(TokenResponse { token }).into_response(),
        LoginOutcome::Invalid => ApiError::unauthorized(BAD_CREDENTIALS)
            .user_facing()
            .into_response(),
        LoginOutcome::Limited(retry_after) => login_limited(retry_after),
        LoginOutcome::Failure(error) => error.into_response(),
    }
}

/// Log out the session behind the request's bearer token.
pub(crate) async fn logout<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
) -> Result<Json<MessageResponse>, ApiError> {
    let Some(db) = &state.db else {
        return Err(ApiError::not_found(NOT_ENABLED).user_facing());
    };
    authenticate_session(&state, &headers).await?;
    let token = token_from_headers(&headers).expect("the token was just validated");
    let hash = auth::hash_token(&token);
    db.delete_session(&hash)
        .await
        .map_err(|_| ApiError::unavailable("session deletion failed").user_facing())?;
    crate::session_memo::forget();
    Ok(Json(MessageResponse {
        message: "ok".to_string(),
    }))
}

/// Delete the account behind the request's bearer token.
pub(crate) async fn delete_user<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, ApiError> {
    let Some(db) = &state.db else {
        return Err(ApiError::not_found(NOT_ENABLED).user_facing());
    };
    let (user, _session) = authenticate_session(&state, &headers).await?;
    let parsed: PasswordBody = serde_json::from_slice(&body)
        .map_err(|_| ApiError::invalid_request(INVALID_REQUEST).user_facing())?;
    let password = parsed
        .password
        .filter(|password| !password.trim().is_empty())
        .ok_or_else(|| ApiError::invalid_request(INVALID_REQUEST).user_facing())?;
    match confirm_password(&state, &user, &password).await {
        Ok(true) => {}
        Ok(false) => return Err(ApiError::unauthorized(BAD_CREDENTIALS).user_facing()),
        Err(retry_after) => return Ok(login_limited(retry_after)),
    }
    db.delete_user(user.id)
        .await
        .map_err(|_| ApiError::unavailable("user deletion failed").user_facing())?;
    crate::session_memo::forget();
    Ok(Json(UsernameResponse {
        username: user.username,
    })
    .into_response())
}

#[cfg(test)]
#[path = "accounts_tests.rs"]
mod tests;
