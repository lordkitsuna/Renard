//! The read-only feed token (decisions-e): a per-user credential that opens
//! `GET /feed/rss` and nothing else, so an RSS reader's stored URL does not
//! carry the user's session token. `/x/feed-token` tells whether one exists,
//! makes a new one (replacing the old; the token is in that answer only)
//! and removes it. Only its sha256 is stored.

use axum::Router;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Json, Response};
use axum::routing::get;
use extractor::Extractor;
use serde::Serialize;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::accounts::{INVALID_SESSION, NOT_ENABLED, authenticate_session};
use crate::api_error::ApiError;
use crate::config::ApiState;

/// The fixed prefix of every feed token: `/feed/rss` tells a feed token
/// from a session token by it.
pub const FEED_TOKEN_PREFIX: &str = "rft_";
/// The 503 text when the token storage fails.
const STORAGE_FAILED: &str = "feed token storage failed";

/// A freshly made feed token.
pub struct NewFeedToken {
    /// The token, shown exactly once.
    pub token: String,
    /// When it was made.
    pub created_at: OffsetDateTime,
}

/// Why a feed token operation failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeedTokenError {
    /// The random bytes could not be drawn.
    Random,
    /// The database refused the write or read.
    Storage,
}

/// Whether `token` has the form of a feed token (the prefix, then 64
/// lower-case hex digits).
#[must_use]
pub fn is_feed_token(token: &str) -> bool {
    token.strip_prefix(FEED_TOKEN_PREFIX).is_some_and(|rest| {
        rest.len() == 64
            && rest
                .chars()
                .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
    })
}

/// The feed URL that carries `token`, under the public base URL.
#[must_use]
pub fn feed_rss_url(public_url: &str, token: &str) -> String {
    format!(
        "{}/feed/rss?authToken={token}",
        public_url.trim_end_matches('/')
    )
}

/// Make a new feed token for `user`, replacing the one they had.
pub async fn rotate_feed_token(db: &db::Db, user: Uuid) -> Result<NewFeedToken, FeedTokenError> {
    let minted = auth::new_token().map_err(|_| FeedTokenError::Random)?;
    let token = format!("{FEED_TOKEN_PREFIX}{}", minted.token);
    let created_at = db
        .set_feed_token(user, &auth::hash_token(&token))
        .await
        .map_err(|_| FeedTokenError::Storage)?;
    Ok(NewFeedToken { token, created_at })
}

/// When `user`'s feed token was made; `None` without one.
pub async fn feed_token_created(
    db: &db::Db,
    user: Uuid,
) -> Result<Option<OffsetDateTime>, FeedTokenError> {
    db.feed_token_created(user)
        .await
        .map_err(|_| FeedTokenError::Storage)
}

/// Remove `user`'s feed token; false when they had none.
pub async fn remove_feed_token(db: &db::Db, user: Uuid) -> Result<bool, FeedTokenError> {
    db.delete_feed_token(user)
        .await
        .map_err(|_| FeedTokenError::Storage)
}

/// The user a feed token belongs to, for `/feed/rss`: 401 for an unknown
/// or replaced token.
pub(crate) async fn feed_token_user(db: &db::Db, token: &str) -> Result<db::User, ApiError> {
    db.feed_token_user(&auth::hash_token(token))
        .await
        .map_err(|_| ApiError::unavailable(STORAGE_FAILED).user_facing())?
        .ok_or_else(|| ApiError::unauthorized(INVALID_SESSION).user_facing())
}

/// The answer of `GET /x/feed-token`.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FeedTokenStatus {
    exists: bool,
    created_at: Option<i64>,
}

/// The answer of `POST /x/feed-token`.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FeedTokenCreated {
    token: String,
    url: String,
    created_at: i64,
}

/// `GET /x/feed-token`: whether the user has a feed token, never the token.
async fn status<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
) -> Result<Response, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let Some(db) = &state.db else {
        return Err(ApiError::not_found(NOT_ENABLED).user_facing());
    };
    let (user, _session) = authenticate_session(&state, &headers).await?;
    let created = feed_token_created(db, user.id)
        .await
        .map_err(|_| ApiError::unavailable(STORAGE_FAILED).user_facing())?;
    Ok(private(
        StatusCode::OK,
        Json(FeedTokenStatus {
            exists: created.is_some(),
            created_at: created.map(millis),
        }),
    ))
}

/// `POST /x/feed-token`: a new feed token, replacing the old one (which
/// stops working); 201 with the token and its feed URL, shown only here.
async fn create<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
) -> Result<Response, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let Some(db) = &state.db else {
        return Err(ApiError::not_found(NOT_ENABLED).user_facing());
    };
    let (user, _session) = authenticate_session(&state, &headers).await?;
    let made = rotate_feed_token(db, user.id)
        .await
        .map_err(|_| ApiError::unavailable(STORAGE_FAILED).user_facing())?;
    Ok(private(
        StatusCode::CREATED,
        Json(FeedTokenCreated {
            url: feed_rss_url(&state.public_url, &made.token),
            token: made.token,
            created_at: millis(made.created_at),
        }),
    ))
}

/// `DELETE /x/feed-token`: remove the feed token; 204, also when there was
/// none.
async fn remove<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
) -> Result<Response, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let Some(db) = &state.db else {
        return Err(ApiError::not_found(NOT_ENABLED).user_facing());
    };
    let (user, _session) = authenticate_session(&state, &headers).await?;
    remove_feed_token(db, user.id)
        .await
        .map_err(|_| ApiError::unavailable(STORAGE_FAILED).user_facing())?;
    Ok(private(StatusCode::NO_CONTENT, ()))
}

/// `body` with `status` and `Cache-Control: private, no-store` (the answer
/// belongs to one user).
fn private(status: StatusCode, body: impl IntoResponse) -> Response {
    let mut response = (status, body).into_response();
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    response
}

/// Unix milliseconds of `at`.
fn millis(at: OffsetDateTime) -> i64 {
    (at.unix_timestamp_nanos() / 1_000_000) as i64
}

/// The `/x/feed-token` route.
pub(crate) fn feed_token_routes<E>() -> Router<ApiState<E>>
where
    E: Extractor + Send + Sync + 'static,
{
    Router::new().route(
        "/x/feed-token",
        get(status::<E>).post(create::<E>).delete(remove::<E>),
    )
}

#[cfg(test)]
#[path = "feed_token_tests.rs"]
mod feed_token_tests;
