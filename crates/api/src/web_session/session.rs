//! The cookie-session login of the web UI under `/ui` (phase 5a).
//!
//! The token of `start_session` travels in the `rp_session` cookie, which
//! only the `/ui` routes accept; the JSON API keeps ignoring cookies.
//! Every POST under `/ui` checks the `Origin` (or `Referer` when there is
//! no Origin) header against the request host, and the mutating routes
//! additionally compare a per-session CSRF token.

use axum::Router;
use axum::body::Bytes;
use axum::extract::{FromRequestParts, Request, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::middleware::{Next, from_fn};
use axum::response::{AppendHeaders, IntoResponse, Json, Response};
use axum::routing::{get, post};
use extractor::Extractor;
use serde::Serialize;
use serde_json::json;

use crate::accounts::{ACCOUNTS_UNAVAILABLE, LoginOutcome, perform_login, storage_warning};
use crate::api_error::ApiError;
use crate::client_addr::PeerAddr;
use crate::config::ApiState;

use super::tokens::{
    cookie_attributes, cookie_token, csrf_token, is_https_request, legacy_cookie_clear, parse_form,
    request_origin_ok, sanitize_next, verify_csrf,
};

/// The name of the session cookie.
pub const COOKIE_NAME: &str = "rp_session";
/// The maximum body of a form POST under `/ui`.
const MAX_FORM_BODY: usize = 4096;
const NOT_ENABLED: &str = "Accounts are not enabled on this instance.";
const TOO_LARGE: &str = "The request body is too large.";
const CROSS_SITE: &str = "Cross-site request rejected.";
const INVALID_CSRF: &str = "Invalid CSRF token.";
const LOGIN_LIMITED: &str = "Too many login attempts. Try again later.";
const CSP: &str = "default-src 'self'; img-src 'self' data:; \
                  media-src 'self' blob: https:; frame-ancestors 'none'; \
                  base-uri 'none'; form-action 'self'";

/// The router of the `/ui` routes, with the web-UI security headers on
/// every response; only the `/ui` paths pass through this router.
pub(crate) fn ui_router<E>() -> Router<ApiState<E>>
where
    E: Extractor + Send + Sync + 'static,
{
    Router::new()
        .route("/ui/login", post(ui_login))
        .route("/ui/logout", post(ui_logout))
        .route("/ui/session", get(ui_session))
        .layer(from_fn(security_headers))
}

/// The web-UI security headers on every `/ui` response; later steps may
/// loosen the CSP per page. A `Cache-Control` header set by the handler
/// (e.g. the static-asset routes) is kept, not replaced by `no-store`.
pub async fn security_headers(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(CSP),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("same-origin"),
    );
    if !headers.contains_key(header::CACHE_CONTROL) {
        headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    response
}

/// The signed-in user behind a valid `rp_session` cookie.
#[derive(Debug, Clone)]
pub struct WebSession {
    /// The username as stored.
    pub username: String,
    /// The CSRF token to compare in mutating requests.
    pub csrf: String,
    /// The stored session-token hash, for deleting the session later.
    pub token_hash: Vec<u8>,
    /// The signed-in user.
    pub user_id: uuid::Uuid,
    /// The signed-in user's account row, as the session lookup found it
    /// (decisions-d: handlers use it instead of looking the session up
    /// again).
    pub user: db::User,
    /// The user's web UI preferences (prefs-2: every page applies them).
    pub prefs: crate::preferences::UiPrefs,
}

/// The rejection of [`WebSession`]: the 404 of an instance without an
/// account database, the 401 of a request without a valid cookie, or the
/// 503 of a database that did not answer.
#[derive(Debug, Clone)]
pub enum WebSessionRejection {
    /// The instance has no account database.
    NotEnabled,
    /// The request carries no valid `rp_session` cookie.
    Unauthorized,
    /// The session or the user's preferences could not be read (logged).
    /// Not a sign-out: the cookie may well be valid.
    Unavailable,
}

impl IntoResponse for WebSessionRejection {
    fn into_response(self) -> Response {
        match self {
            Self::NotEnabled => ApiError::not_found(NOT_ENABLED)
                .user_facing()
                .into_response(),
            Self::Unauthorized => (
                StatusCode::UNAUTHORIZED,
                Json(json!({"error": "unauthorized", "message": "Not signed in."})),
            )
                .into_response(),
            Self::Unavailable => ApiError::service_unavailable(ACCOUNTS_UNAVAILABLE)
                .user_facing()
                .into_response(),
        }
    }
}

/// The outcome of a request's [`WebSession`] lookup, kept as a request
/// extension so that a later extractor reuses it (the web UI resolves it
/// once in a middleware, before the page handler runs).
#[derive(Debug, Clone)]
pub struct ResolvedWebSession(pub Result<WebSession, WebSessionRejection>);

impl WebSession {
    /// The web session of a request with these headers.
    ///
    /// # Errors
    /// [`WebSessionRejection::NotEnabled`] without an account database,
    /// `Unauthorized` without a valid `rp_session` cookie, `Unavailable`
    /// (logged) when the session or the preferences cannot be read.
    pub async fn resolve<E>(
        state: &ApiState<E>,
        headers: &HeaderMap,
    ) -> Result<Self, WebSessionRejection> {
        let Some(db) = &state.db else {
            return Err(WebSessionRejection::NotEnabled);
        };
        let Some(token) = cookie_token(headers) else {
            return Err(WebSessionRejection::Unauthorized);
        };
        let hash = auth::hash_token(&token);
        let found = crate::session_memo::session_user(db, &hash)
            .await
            .map_err(|error| {
                storage_warning("looking up a web session", &error);
                WebSessionRejection::Unavailable
            })?;
        let Some((user, _session)) = found else {
            return Err(WebSessionRejection::Unauthorized);
        };
        let prefs = crate::preferences::load_prefs(state, user.id)
            .await
            .map_err(|_| WebSessionRejection::Unavailable)?;
        Ok(Self {
            csrf: csrf_token(&token),
            token_hash: hash,
            user_id: user.id,
            username: user.username.clone(),
            user,
            prefs,
        })
    }
}

impl<E> FromRequestParts<ApiState<E>> for WebSession
where
    E: Extractor + Send + Sync + 'static,
{
    type Rejection = WebSessionRejection;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &ApiState<E>,
    ) -> Result<Self, Self::Rejection> {
        if let Some(ResolvedWebSession(resolved)) = parts.extensions.get::<ResolvedWebSession>() {
            return resolved.clone();
        }
        let resolved = Self::resolve(state, &parts.headers).await;
        parts
            .extensions
            .insert(ResolvedWebSession(resolved.clone()));
        resolved
    }
}

/// A 303 redirect to `location`.
fn redirect(location: &str) -> Response {
    (StatusCode::SEE_OTHER, [(header::LOCATION, location)]).into_response()
}

/// A plain-text body with the given status.
fn text(status: StatusCode, message: &str) -> Response {
    let message = message.to_owned();
    (status, [(header::CONTENT_TYPE, "text/plain")], message).into_response()
}

/// The response of the `rp_session` cookie of the request, if any.
#[derive(Serialize)]
struct SessionResponse {
    username: String,
    csrf: String,
}

/// POST /ui/login: check the origin, the limiter, and the credentials;
/// on success set the `rp_session` cookie and redirect to `next`.
async fn ui_login<E>(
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
    if body.len() > MAX_FORM_BODY {
        return text(StatusCode::PAYLOAD_TOO_LARGE, TOO_LARGE);
    }
    let trust = state.limits.trust_forwarded_for();
    if !request_origin_ok(&headers, peer, trust) {
        return text(StatusCode::FORBIDDEN, CROSS_SITE);
    }
    let mut fields = parse_form(&String::from_utf8_lossy(&body));
    let next = fields.remove("next").unwrap_or_default();
    let (username, password) = match (fields.remove("username"), fields.remove("password")) {
        (Some(username), Some(password)) if !username.is_empty() && !password.is_empty() => {
            (username, password)
        }
        _ => return redirect("/ui/login?error=invalid"),
    };
    match perform_login(&state, &peer, &headers, &username, &password).await {
        LoginOutcome::Success(token) => {
            let secure = is_https_request(&headers, peer, trust);
            let cookie = format!(
                "{}={}; {}",
                COOKIE_NAME,
                token,
                cookie_attributes(state.accounts.session_ttl_secs, secure)
            );
            (
                StatusCode::SEE_OTHER,
                [(header::LOCATION, sanitize_next(&next))],
                AppendHeaders([
                    (header::SET_COOKIE, cookie),
                    (header::SET_COOKIE, legacy_cookie_clear(secure)),
                ]),
            )
                .into_response()
        }
        LoginOutcome::Invalid => redirect("/ui/login?error=invalid"),
        LoginOutcome::Limited(retry_after) => (
            StatusCode::TOO_MANY_REQUESTS,
            [(header::RETRY_AFTER, retry_after.to_string())],
            [(header::CONTENT_TYPE, "text/plain")],
            LOGIN_LIMITED,
        )
            .into_response(),
        LoginOutcome::Failure(error) => error.into_response(),
    }
}

/// POST /ui/logout: delete the session of the request's cookie (with a
/// matching CSRF token), clear the cookie, and redirect to /ui/login.
async fn ui_logout<E>(
    State(state): State<ApiState<E>>,
    session: Result<WebSession, WebSessionRejection>,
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
    if body.len() > MAX_FORM_BODY {
        return text(StatusCode::PAYLOAD_TOO_LARGE, TOO_LARGE);
    }
    let trust = state.limits.trust_forwarded_for();
    if !request_origin_ok(&headers, peer, trust) {
        return text(StatusCode::FORBIDDEN, CROSS_SITE);
    }
    // Without a valid session, log out is a no-op redirect to /ui/login.
    let session = match session {
        Ok(session) => session,
        Err(WebSessionRejection::NotEnabled) => {
            return ApiError::not_found(NOT_ENABLED)
                .user_facing()
                .into_response();
        }
        Err(WebSessionRejection::Unauthorized) => return redirect("/ui/login"),
        Err(rejection @ WebSessionRejection::Unavailable) => return rejection.into_response(),
    };
    let fields = parse_form(&String::from_utf8_lossy(&body));
    let Some(csrf) = fields.get("csrf") else {
        return text(StatusCode::FORBIDDEN, INVALID_CSRF);
    };
    if !verify_csrf(&session, csrf) {
        return text(StatusCode::FORBIDDEN, INVALID_CSRF);
    };
    let db = state.db.as_ref().expect("the database was checked above");
    let secure = is_https_request(&headers, peer, trust);
    let cleared = format!("{}={}; {}", COOKIE_NAME, "", cookie_attributes(0, secure));
    // `Ok(false)` means the session row is already gone (for example a second
    // logout from another tab): the user is signed out either way.
    if db.delete_session(&session.token_hash).await.is_err() {
        return ApiError::unavailable("session deletion failed")
            .user_facing()
            .into_response();
    }
    crate::session_memo::forget();
    (
        StatusCode::SEE_OTHER,
        [(header::LOCATION, "/ui/login")],
        AppendHeaders([
            (header::SET_COOKIE, cleared),
            (header::SET_COOKIE, legacy_cookie_clear(secure)),
        ]),
    )
        .into_response()
}

/// GET /ui/session: the username and CSRF token of the request's cookie
/// session, or a 401 when there is no valid session.
async fn ui_session(session: Result<WebSession, WebSessionRejection>) -> Response {
    match session {
        Ok(session) => (
            StatusCode::OK,
            Json(SessionResponse {
                username: session.username,
                csrf: session.csrf,
            }),
        )
            .into_response(),
        Err(rejection) => rejection.into_response(),
    }
}
