//! A signed-in user's own YouTube cookies (yt-auth-3): store, inspect,
//! remove and test them. The cookie jar itself is never returned, logged
//! or put in an error; it is stored only as an envelope bound to the user
//! (db `youtube_accounts`).
//!
//! - `GET /x/youtube/cookies` — `{stored, updatedAt, lastTestAt, lastTestResult}`
//! - `PUT /x/youtube/cookies` — body `{"cookies": "<cookies.txt or Cookie header>"}`
//! - `DELETE /x/youtube/cookies` — 204
//! - `POST /x/youtube/cookies/test` — one signed-in player request for a fixed
//!   public video (owner-approved), at most once a minute per user.
//!
//! Session sign-in only (API keys are refused), like the other routes that
//! manage credentials.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::Json;
use axum::Router;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use extractor::{ExtractError, Extractor};
use model::credentials::Credentials;
use model::streams::Streams;
use model::video_id::VideoId;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::accounts::{NOT_ENABLED, authenticate_session, key_from_headers};
use crate::api_error::ApiError;
use crate::config::ApiState;
use crate::youtube_cookie_input::{MAX_COOKIE_INPUT_BYTES, normalize_cookie_input};

/// The public video the test plays ("Me at the zoo").
const TEST_VIDEO_ID: &str = "jNQXAC9IVRw";

/// The shortest gap between two tests of one user's cookies.
pub const TEST_INTERVAL: Duration = Duration::from_secs(60);

/// The largest accepted request body (the JSON around the paste).
const MAX_BODY_BYTES: usize = MAX_COOKIE_INPUT_BYTES + 1024;

/// The cookie routes' share of the API state: the sealing key (absent =
/// the feature is off) and the per-user test clock.
#[derive(Clone, Default)]
pub struct YouTubeCookies {
    key: Option<Arc<db::TokenKey>>,
    last_test: Arc<Mutex<HashMap<Uuid, Instant>>>,
}

impl YouTubeCookies {
    /// The routes, enabled with `key` (derived with
    /// [`db::YOUTUBE_COOKIE_KEY_DOMAIN`]); `None` turns them off (503).
    #[must_use]
    pub fn new(key: Option<db::TokenKey>) -> Self {
        Self {
            key: key.map(Arc::new),
            last_test: Arc::default(),
        }
    }

    /// Whether the routes are on (a sealing key is configured).
    #[must_use]
    pub fn enabled(&self) -> bool {
        self.key.is_some()
    }

    /// The routes turned off.
    #[must_use]
    pub fn disabled() -> Self {
        Self::default()
    }

    /// Claims the user's test slot at `now`; the seconds to wait when the
    /// previous test is under [`TEST_INTERVAL`] old.
    fn claim_test(&self, user: Uuid, now: Instant) -> Result<(), u64> {
        // Poisoned: a panic mid-update; refuse rather than trust it.
        let Ok(mut last) = self.last_test.lock() else {
            return Err(TEST_INTERVAL.as_secs());
        };
        last.retain(|_, at| now.duration_since(*at) < TEST_INTERVAL);
        if let Some(at) = last.get(&user) {
            let wait = TEST_INTERVAL.saturating_sub(now.duration_since(*at));
            return Err(wait.as_secs().max(1));
        }
        last.insert(user, now);
        Ok(())
    }
}

/// `GET /x/youtube/cookies` (and the answer of a store).
#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CookieStatus {
    /// Whether the user has cookies stored.
    pub stored: bool,
    /// When they were stored (Unix milliseconds).
    pub updated_at: Option<i64>,
    /// When they were last tested (Unix milliseconds).
    pub last_test_at: Option<i64>,
    /// The latest test result (`working`, `bot_check`, `expired`, `invalid`).
    pub last_test_result: Option<&'static str>,
}

impl CookieStatus {
    fn from_account(account: Option<db::YouTubeAccount>) -> Self {
        match account {
            None => Self {
                stored: false,
                updated_at: None,
                last_test_at: None,
                last_test_result: None,
            },
            Some(account) => Self {
                stored: true,
                updated_at: Some(unix_ms(account.updated_at)),
                last_test_at: account.last_test_at.map(unix_ms),
                last_test_result: account.last_test_result.map(db::YouTubeCookieTest::as_str),
            },
        }
    }
}

/// `POST /x/youtube/cookies/test`
#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CookieTestResponse {
    /// The outcome (`working`, `bot_check`, `expired`, `invalid`).
    pub result: &'static str,
}

#[derive(Deserialize)]
struct StoreBody {
    cookies: String,
}

fn unix_ms(at: OffsetDateTime) -> i64 {
    i64::try_from(at.unix_timestamp_nanos() / 1_000_000).unwrap_or(i64::MAX)
}

fn disabled() -> ApiError {
    ApiError::service_unavailable("YouTube cookies are not configured on this instance")
        .user_facing()
}

fn storage_error() -> ApiError {
    ApiError::service_unavailable("Your YouTube cookies are temporarily unavailable").user_facing()
}

/// The signed-in user, the database and the key, or the refusal.
async fn context<E>(
    state: &ApiState<E>,
    headers: &HeaderMap,
) -> Result<(Uuid, db::Db, Arc<db::TokenKey>), ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let Some(database) = state.db.clone() else {
        return Err(ApiError::not_found(NOT_ENABLED).user_facing());
    };
    if key_from_headers(headers).is_some() {
        return Err(ApiError::unauthorized("An invalid Session ID was provided.").user_facing());
    }
    let (user, _session) = authenticate_session(state, headers).await?;
    let Some(key) = state.youtube_cookies.key.clone() else {
        return Err(disabled());
    };
    Ok((user.id, database, key))
}

async fn status<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
) -> Result<Json<CookieStatus>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let (user, database, _key) = context(&state, &headers).await?;
    let account = database
        .youtube_account(user)
        .await
        .map_err(|_| storage_error())?;
    Ok(Json(CookieStatus::from_account(account)))
}

async fn store<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    body: Request,
) -> Result<Json<CookieStatus>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let (user, database, key) = context(&state, &headers).await?;
    let Ok(bytes) = axum::body::to_bytes(body.into_body(), MAX_BODY_BYTES).await else {
        return Err(ApiError::invalid_request(
            "That is too large for a YouTube cookie export (at most 32 KiB).",
        )
        .user_facing());
    };
    let Ok(parsed) = serde_json::from_slice::<StoreBody>(&bytes) else {
        return Err(
            ApiError::invalid_request("Send {\"cookies\": \"...\"} as JSON.").user_facing(),
        );
    };
    let now = OffsetDateTime::now_utc().unix_timestamp();
    let cookie = normalize_cookie_input(&parsed.cookies, now)
        .map_err(|error| ApiError::invalid_request(error.to_string()).user_facing())?;
    let account = database
        .upsert_youtube_cookie(&key, user, &cookie)
        .await
        .map_err(|_| storage_error())?;
    Ok(Json(CookieStatus::from_account(Some(account))))
}

async fn remove<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
) -> Result<StatusCode, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let (user, database, _key) = context(&state, &headers).await?;
    database
        .delete_youtube_account(user)
        .await
        .map_err(|_| storage_error())?;
    Ok(StatusCode::NO_CONTENT)
}

async fn test<E>(State(state): State<ApiState<E>>, headers: HeaderMap) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    match run_test(&state, &headers).await {
        Ok(result) => Json(CookieTestResponse {
            result: result.as_str(),
        })
        .into_response(),
        Err(TestRefusal::Api(error)) => error.into_response(),
        Err(TestRefusal::TooSoon(wait)) => ApiError::too_many_requests(wait),
    }
}

enum TestRefusal {
    Api(ApiError),
    TooSoon(u64),
}

impl From<ApiError> for TestRefusal {
    fn from(error: ApiError) -> Self {
        Self::Api(error)
    }
}

async fn run_test<E>(
    state: &ApiState<E>,
    headers: &HeaderMap,
) -> Result<db::YouTubeCookieTest, TestRefusal>
where
    E: Extractor + Send + Sync + 'static,
{
    let (user, database, key) = context(state, headers).await?;
    let cookie = match database.youtube_cookie(&key, user).await {
        Ok(Some(cookie)) => cookie,
        Ok(None) => {
            return Err(
                ApiError::not_found("No YouTube cookies are stored for this account")
                    .user_facing()
                    .into(),
            );
        }
        // Another key or a tampered row: the stored cookie is unusable.
        Err(db::DbError::SecretSeal) => {
            return record(&database, user, db::YouTubeCookieTest::Invalid).await;
        }
        Err(_) => return Err(storage_error().into()),
    };
    state
        .youtube_cookies
        .claim_test(user, Instant::now())
        .map_err(TestRefusal::TooSoon)?;
    let Some(credentials) = Credentials::from_cookie_header(cookie.expose()) else {
        return record(&database, user, db::YouTubeCookieTest::Invalid).await;
    };
    let video = VideoId::try_new(TEST_VIDEO_ID).expect("the test video id is valid");
    let outcome = state
        .extractor
        .streams_with_credentials(&video, &credentials)
        .await;
    let result = classify_test(outcome).map_err(TestRefusal::Api)?;
    record(&database, user, result).await
}

async fn record(
    database: &db::Db,
    user: Uuid,
    result: db::YouTubeCookieTest,
) -> Result<db::YouTubeCookieTest, TestRefusal> {
    database
        .record_youtube_cookie_test(user, result)
        .await
        .map_err(|_| TestRefusal::Api(storage_error()))?;
    Ok(result)
}

/// Turns the signed-in fetch into a verdict about the cookies. Failures
/// that say nothing about them (throttling, an upstream outage, the test
/// video itself) are errors and are not recorded.
pub(crate) fn classify_test(
    outcome: Result<Streams, ExtractError>,
) -> Result<db::YouTubeCookieTest, ApiError> {
    match outcome {
        Ok(streams) if !streams.video_streams.is_empty() || !streams.audio_streams.is_empty() => {
            Ok(db::YouTubeCookieTest::Working)
        }
        Ok(_) => Ok(db::YouTubeCookieTest::BotCheck),
        Err(ExtractError::CredentialsRejected) => Ok(db::YouTubeCookieTest::Expired),
        Err(ExtractError::Unavailable { reason }) => {
            let reason = reason.to_lowercase();
            if reason.contains("bot") || reason.contains("sign in") {
                Ok(db::YouTubeCookieTest::BotCheck)
            } else {
                Err(
                    ApiError::upstream("The test video could not be played; try again later")
                        .user_facing(),
                )
            }
        }
        Err(ExtractError::Throttled) => Err(ApiError::throttled(
            "YouTube is rate limiting this server; try again later",
        )),
        Err(_) => Err(ApiError::upstream("upstream error")),
    }
}

/// The `/x/youtube/cookies` routes.
pub(crate) fn youtube_cookie_routes<E>() -> Router<ApiState<E>>
where
    E: Extractor + Send + Sync + 'static,
{
    Router::new()
        .route(
            "/x/youtube/cookies",
            get(status::<E>).put(store::<E>).delete(remove::<E>),
        )
        .route("/x/youtube/cookies/test", post(test::<E>))
}

#[cfg(test)]
#[path = "x_youtube_cookies_tests.rs"]
mod tests;
