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
    /// The session keeper (sabr-web-1), when configured: it holds every
    /// saved session and keeps its cookies renewed.
    keeper: Option<extractor::SessionKeeper>,
    /// When the keeper last stored each user's renewed cookies, since the
    /// server started.
    renewed: Arc<Mutex<HashMap<Uuid, OffsetDateTime>>>,
    /// Accounts YouTube is refusing, paused for a while (fix-account-pause).
    refusals: Arc<crate::account_refusal::AccountRefusals>,
    /// Signed-in viewers' playback reports (yt-watch-reports).
    pub(crate) watch_reports: Arc<crate::watch_reports::WatchReports>,
    /// The watch page's signed-in player answers, waiting for the
    /// manifest request of the same viewer (decisions-f2).
    pub(crate) player_handoff: Arc<crate::player_handoff::PlayerHandoff>,
    /// Signed-in answers kept for a resume of the same video
    /// (fix-resume-refetch).
    pub(crate) kept_answers: Arc<crate::kept_answers::KeptAnswers>,
}

impl YouTubeCookies {
    /// The routes, enabled with `key` (derived with
    /// [`db::YOUTUBE_COOKIE_KEY_DOMAIN`]); `None` turns them off (503).
    #[must_use]
    pub fn new(key: Option<db::TokenKey>) -> Self {
        Self {
            key: key.map(Arc::new),
            last_test: Arc::default(),
            keeper: None,
            renewed: Arc::default(),
            refusals: Arc::default(),
            watch_reports: Arc::default(),
            player_handoff: Arc::default(),
            kept_answers: Arc::default(),
        }
    }

    /// The same routes, with `keeper` holding the saved sessions.
    #[must_use]
    pub fn with_keeper(mut self, keeper: extractor::SessionKeeper) -> Self {
        self.keeper = Some(keeper);
        self
    }

    /// The session keeper, when configured.
    #[must_use]
    pub fn keeper(&self) -> Option<&extractor::SessionKeeper> {
        self.keeper.as_ref()
    }

    /// Records that the keeper stored `user`'s renewed cookies just now.
    pub(crate) fn note_renewed(&self, user: Uuid) {
        // Poisoned: a panic mid-update; the time is only informative.
        if let Ok(mut renewed) = self.renewed.lock() {
            renewed.insert(user, OffsetDateTime::now_utc());
        }
    }

    /// Forgets the renewal time of cookies `user` replaced or removed.
    pub(crate) fn forget_renewed(&self, user: Uuid) {
        if let Ok(mut renewed) = self.renewed.lock() {
            renewed.remove(&user);
        }
    }

    /// When the keeper last stored `user`'s renewed cookies, if it has
    /// since the server started.
    pub(crate) fn renewed_at(&self, user: Uuid) -> Option<OffsetDateTime> {
        self.renewed.lock().ok()?.get(&user).copied()
    }

    /// The database and sealing key, when the feature is on.
    pub(crate) fn database_and_key<E>(
        &self,
        state: &ApiState<E>,
    ) -> Option<(db::Db, Arc<db::TokenKey>)> {
        database_and_key(state).ok()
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

pub(crate) fn unix_ms(at: OffsetDateTime) -> i64 {
    i64::try_from(at.unix_timestamp_nanos() / 1_000_000).unwrap_or(i64::MAX)
}

/// Why a cookie operation did not happen. [`CookieOpError::message`] is
/// safe to show the user (never a cookie value).
#[derive(Debug)]
pub enum CookieOpError {
    /// No sealing key is configured (the feature is off).
    Disabled,
    /// The user has no stored cookies (test only).
    NotStored,
    /// The paste was refused; the reason names no value.
    Invalid(String),
    /// A test ran less than [`TEST_INTERVAL`] ago; seconds to wait.
    TooSoon(u64),
    /// The database failed.
    Storage,
    /// The test fetch failed for a reason that says nothing about the
    /// cookies (nothing recorded).
    Upstream(ApiError),
}

impl CookieOpError {
    /// The user-facing explanation.
    #[must_use]
    pub fn message(&self) -> String {
        match self {
            Self::Disabled => "YouTube cookies are not configured on this instance.".to_owned(),
            Self::NotStored => "No YouTube cookies are stored for this account.".to_owned(),
            Self::Invalid(reason) => reason.clone(),
            Self::TooSoon(wait) => format!("Please wait {wait} seconds before testing again."),
            Self::Storage => {
                "Your YouTube cookies are temporarily unavailable. Please try again in a minute."
                    .to_owned()
            }
            Self::Upstream(error) => error.message().to_owned(),
        }
    }

    fn into_response(self) -> Response {
        match self {
            Self::Disabled => ApiError::service_unavailable(self.message())
                .user_facing()
                .into_response(),
            Self::NotStored => ApiError::not_found(self.message())
                .user_facing()
                .into_response(),
            Self::Invalid(reason) => ApiError::invalid_request(reason)
                .user_facing()
                .into_response(),
            Self::TooSoon(wait) => ApiError::too_many_requests(wait),
            Self::Storage => ApiError::service_unavailable(self.message())
                .user_facing()
                .into_response(),
            Self::Upstream(error) => error.into_response(),
        }
    }
}

/// [`CookieOpError::Storage`] for `error`, logged: the user only sees
/// "try again", so the journal keeps why. Database errors carry no
/// cookie value.
fn storage_failed(error: db::DbError) -> CookieOpError {
    eprintln!(
        "{} WARN youtube cookies: the database failed: {error}",
        OffsetDateTime::now_utc()
            .format(&time::format_description::well_known::Rfc3339)
            .unwrap_or_default()
    );
    CookieOpError::Storage
}

fn database_and_key<E>(state: &ApiState<E>) -> Result<(db::Db, Arc<db::TokenKey>), CookieOpError> {
    let Some(key) = state.youtube_cookies.key.clone() else {
        return Err(CookieOpError::Disabled);
    };
    let Some(database) = state.db.clone() else {
        return Err(CookieOpError::Disabled);
    };
    Ok((database, key))
}

/// The user's stored-cookie status (`None`: nothing stored).
///
/// # Errors
/// [`CookieOpError::Disabled`] or [`CookieOpError::Storage`].
pub async fn youtube_cookie_status<E>(
    state: &ApiState<E>,
    user: Uuid,
) -> Result<Option<db::YouTubeAccount>, CookieOpError> {
    let (database, _key) = database_and_key(state)?;
    database.youtube_account(user).await.map_err(storage_failed)
}

/// The viewer's own stored cookies as request credentials, for a signed-in
/// retry (yt-auth-4); `None` when the feature is off, the viewer is
/// anonymous, nothing is stored, or the envelope does not open.
pub async fn viewer_credentials<E>(state: &ApiState<E>, headers: &HeaderMap) -> Option<Credentials>
where
    E: Extractor + Send + Sync + 'static,
{
    let (database, key) = database_and_key(state).ok()?;
    let user = crate::sabr_proxy::viewer_id(state, headers).await?;
    if account_paused(state, user) {
        return None;
    }
    // A failed lookup serves the viewer as a guest; the journal says why.
    let cookie = database
        .youtube_cookie(&key, user)
        .await
        .map_err(storage_failed)
        .ok()??;
    Credentials::from_cookie_header(cookie.expose())
}

/// Whether `user`'s signed-in requests are paused (fix-account-pause):
/// both credential lookups then answer `None`, so every signed-in path
/// serves them as a guest until the pause ends.
fn account_paused<E>(state: &ApiState<E>, user: Uuid) -> bool {
    state.youtube_cookies.refusals.paused(user, Instant::now())
}

/// Notes how a signed-in fetch for the viewer of `headers` went: a
/// success clears their refusals and keeps the answer's playback report
/// URLs; YouTube's bare refusal counts towards
/// pausing their signed-in requests, and starting a pause is logged.
pub(crate) async fn note_signed_in<E>(
    state: &ApiState<E>,
    headers: &HeaderMap,
    video_id: &VideoId,
    outcome: Result<&Streams, &ExtractError>,
) where
    E: Extractor + Send + Sync + 'static,
{
    let refusals = &state.youtube_cookies.refusals;
    match outcome {
        Ok(streams) => {
            if let Some(user) = crate::sabr_proxy::viewer_id(state, headers).await {
                refusals.note_success(user);
                // fix-resume-refetch: a later request of theirs for this
                // video (a resume after a pause) is answered from this one.
                state.youtube_cookies.kept_answers.keep(
                    user,
                    video_id.as_str(),
                    streams.clone(),
                    Instant::now(),
                    crate::kept_answers::now_secs(),
                );
                // yt-watch-reports: the viewer watches signed in, so their
                // player's reports go to YouTube as theirs.
                if let Some(urls) = &streams.watch_reports {
                    state.youtube_cookies.watch_reports.offer(
                        user,
                        video_id.as_str(),
                        urls.clone(),
                        Instant::now(),
                    );
                }
            }
        }
        Err(error) if crate::account_refusal::is_account_refusal(error) => {
            let Some(user) = crate::sabr_proxy::viewer_id(state, headers).await else {
                return;
            };
            let now = Instant::now();
            if refusals
                .note_refused(user, video_id.as_str(), now)
                .is_some()
            {
                eprintln!(
                    "{} WARN streams: YouTube refuses user {user}'s signed-in requests \
                     (\"{error}\" on {} videos within {} min): signed-in requests \
                     pause for {} min, the viewer is served as a guest",
                    OffsetDateTime::now_utc()
                        .format(&time::format_description::well_known::Rfc3339)
                        .unwrap_or_default(),
                    crate::account_refusal::VIDEOS_TO_PAUSE,
                    crate::account_refusal::WINDOW.as_secs() / 60,
                    crate::account_refusal::PAUSE.as_secs() / 60,
                );
            }
        }
        Err(_) => {}
    }
}

/// The viewer's YouTube session as the session keeper holds it right now
/// (sabr-web-4): read live from the keeper's browser, not the database
/// copy, which trails it by up to [`crate::KEEP_INTERVAL`]. `None` when no
/// keeper runs, the viewer is anonymous, or their session is not kept (or
/// was signed out).
pub async fn kept_viewer_credentials<E>(
    state: &ApiState<E>,
    headers: &HeaderMap,
) -> Option<Credentials>
where
    E: Extractor + Send + Sync + 'static,
{
    state.youtube_cookies.keeper()?;
    let user = crate::sabr_proxy::viewer_id(state, headers).await?;
    kept_user_credentials(state, user).await
}

/// [`kept_viewer_credentials`] for a viewer already known as `user`.
pub(crate) async fn kept_user_credentials<E>(state: &ApiState<E>, user: Uuid) -> Option<Credentials>
where
    E: Extractor + Send + Sync + 'static,
{
    let keeper = state.youtube_cookies.keeper()?;
    if account_paused(state, user) {
        return None;
    }
    match keeper.cookie(&user.to_string()).await {
        Ok(Some(extractor::KeptSession::Cookie(cookie))) => Credentials::from_cookie_header(cookie),
        _ => None,
    }
}

/// The watch page's signed-in answer for `user` and `video_id`, when it
/// left one under a minute ago ([`crate::player_handoff`]); never while
/// their signed-in requests are paused.
pub(crate) fn take_player_handoff<E>(
    state: &ApiState<E>,
    user: Uuid,
    video_id: &VideoId,
) -> Option<Streams> {
    if account_paused(state, user) {
        return None;
    }
    state
        .youtube_cookies
        .player_handoff
        .take(user, video_id.as_str(), Instant::now())
}

/// The signed-in answer kept for `user` and `video_id` from an earlier
/// request ([`crate::kept_answers`]); never while their signed-in
/// requests are paused.
pub(crate) fn reusable_answer<E>(
    state: &ApiState<E>,
    user: Uuid,
    video_id: &VideoId,
) -> Option<Streams> {
    if account_paused(state, user) {
        return None;
    }
    state.youtube_cookies.kept_answers.get(
        user,
        video_id.as_str(),
        Instant::now(),
        crate::kept_answers::now_secs(),
    )
}

/// Validates and stores the user's pasted cookies (a cookies.txt export or
/// a `Cookie` header value), replacing any earlier ones.
///
/// # Errors
/// [`CookieOpError::Invalid`] with the reason, or `Disabled` / `Storage`.
pub async fn store_youtube_cookie<E>(
    state: &ApiState<E>,
    user: Uuid,
    pasted: &str,
) -> Result<db::YouTubeAccount, CookieOpError> {
    let (database, key) = database_and_key(state)?;
    let now = OffsetDateTime::now_utc().unix_timestamp();
    let cookie = normalize_cookie_input(pasted, now)
        .map_err(|error| CookieOpError::Invalid(error.to_string()))?;
    let account = database
        .upsert_youtube_cookie(&key, user, &cookie)
        .await
        .map_err(storage_failed)?;
    crate::youtube_session_keep::keep_saved_cookie(state, user, &cookie);
    Ok(account)
}

/// Removes the user's stored cookies (idempotent).
///
/// # Errors
/// `Disabled` / `Storage`.
pub async fn remove_youtube_cookie<E>(
    state: &ApiState<E>,
    user: Uuid,
) -> Result<(), CookieOpError> {
    let (database, _key) = database_and_key(state)?;
    database
        .delete_youtube_account(user)
        .await
        .map_err(storage_failed)?;
    crate::youtube_session_keep::forget_removed_cookie(state, user);
    Ok(())
}

/// Tests the user's stored cookies with one signed-in player request
/// (at most once per [`TEST_INTERVAL`] per user) and records the verdict.
///
/// # Errors
/// See [`CookieOpError`].
pub async fn test_youtube_cookie<E>(
    state: &ApiState<E>,
    user: Uuid,
) -> Result<db::YouTubeCookieTest, CookieOpError>
where
    E: Extractor + Send + Sync + 'static,
{
    let (database, key) = database_and_key(state)?;
    let cookie = match database.youtube_cookie(&key, user).await {
        Ok(Some(cookie)) => cookie,
        Ok(None) => return Err(CookieOpError::NotStored),
        // Another key or a tampered row: the stored cookie is unusable.
        Err(db::DbError::SecretSeal) => {
            return record(&database, user, db::YouTubeCookieTest::Invalid).await;
        }
        Err(error) => return Err(storage_failed(error)),
    };
    state
        .youtube_cookies
        .claim_test(user, Instant::now())
        .map_err(CookieOpError::TooSoon)?;
    let Some(credentials) = Credentials::from_cookie_header(cookie.expose()) else {
        return record(&database, user, db::YouTubeCookieTest::Invalid).await;
    };
    let Ok(video) = VideoId::try_new(TEST_VIDEO_ID) else {
        return Err(CookieOpError::Upstream(ApiError::upstream(
            "upstream error",
        )));
    };
    let outcome = state
        .extractor
        .streams_with_credentials(&video, &credentials)
        .await;
    let result = classify_test(outcome).map_err(CookieOpError::Upstream)?;
    record(&database, user, result).await
}

async fn record(
    database: &db::Db,
    user: Uuid,
    result: db::YouTubeCookieTest,
) -> Result<db::YouTubeCookieTest, CookieOpError> {
    database
        .record_youtube_cookie_test(user, result)
        .await
        .map_err(storage_failed)?;
    Ok(result)
}

/// The signed-in user behind a JSON request (session only), or the refusal.
async fn caller<E>(state: &ApiState<E>, headers: &HeaderMap) -> Result<Uuid, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    if state.db.is_none() {
        return Err(ApiError::not_found(NOT_ENABLED).user_facing());
    }
    if key_from_headers(headers).is_some() {
        return Err(ApiError::unauthorized("An invalid Session ID was provided.").user_facing());
    }
    authenticate_session(state, headers)
        .await
        .map(|(user, _session)| user.id)
}

async fn status<E>(State(state): State<ApiState<E>>, headers: HeaderMap) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    let user = match caller(&state, &headers).await {
        Ok(user) => user,
        Err(error) => return error.into_response(),
    };
    match youtube_cookie_status(&state, user).await {
        Ok(account) => Json(CookieStatus::from_account(account)).into_response(),
        Err(error) => error.into_response(),
    }
}

async fn store<E>(State(state): State<ApiState<E>>, headers: HeaderMap, body: Request) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    let user = match caller(&state, &headers).await {
        Ok(user) => user,
        Err(error) => return error.into_response(),
    };
    let Ok(bytes) = axum::body::to_bytes(body.into_body(), MAX_BODY_BYTES).await else {
        return CookieOpError::Invalid(
            "That is too large for a YouTube cookie export (at most 32 KiB).".to_owned(),
        )
        .into_response();
    };
    let Ok(parsed) = serde_json::from_slice::<StoreBody>(&bytes) else {
        return CookieOpError::Invalid("Send {\"cookies\": \"...\"} as JSON.".to_owned())
            .into_response();
    };
    match store_youtube_cookie(&state, user, &parsed.cookies).await {
        Ok(account) => Json(CookieStatus::from_account(Some(account))).into_response(),
        Err(error) => error.into_response(),
    }
}

async fn remove<E>(State(state): State<ApiState<E>>, headers: HeaderMap) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    let user = match caller(&state, &headers).await {
        Ok(user) => user,
        Err(error) => return error.into_response(),
    };
    match remove_youtube_cookie(&state, user).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(error) => error.into_response(),
    }
}

async fn test<E>(State(state): State<ApiState<E>>, headers: HeaderMap) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    let user = match caller(&state, &headers).await {
        Ok(user) => user,
        Err(error) => return error.into_response(),
    };
    match test_youtube_cookie(&state, user).await {
        Ok(result) => Json(CookieTestResponse {
            result: result.as_str(),
        })
        .into_response(),
        Err(error) => error.into_response(),
    }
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
        Err(error) if error.is_login_wall() => Ok(db::YouTubeCookieTest::BotCheck),
        Err(ExtractError::Unavailable { .. }) => Err(ApiError::upstream(
            "The test video could not be played; try again later",
        )
        .user_facing()),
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
