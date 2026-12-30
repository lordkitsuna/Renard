//! The login gate (`[accounts] login_required`): with it on, Renard serves
//! nobody who is not signed in to a Renard account. Meant for a private
//! household instance: wide use from one address is what gets an address
//! blocked by YouTube.
//!
//! A request passes when it carries any Renard credential:
//! - the web UI's session cookie,
//! - a login token (`Authorization: <token>` or `Bearer <token>`, Piped
//!   style, or the `authToken` query parameter the Piped feed uses),
//! - an API key (`Authorization: Key <key>`),
//! - on `/feed/rss` only, a read-only feed token in `authToken`.
//!
//! A few routes stay open because they cannot carry one or reveal
//! nothing: the health check, `/config`, the login routes, the web UI's
//! static files, and `/proxy/...`, whose URLs are signed (`qhash`, the
//! `[proxy] hash_secret` the server already requires) and only handed out
//! inside authenticated answers. Anything else answers 401, and web pages
//! redirect to the sign-in page (which returns to the page afterwards).

use axum::extract::{Request, State};
use axum::http::{HeaderMap, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use serde_json::json;

use crate::ApiState;
use crate::accounts::{
    ACCOUNTS_UNAVAILABLE, key_from_headers, storage_warning, token_from_headers,
};
use crate::error_code;
use crate::web_session::cookie_token;

/// The one route a feed token opens.
const FEED_RSS: &str = "/feed/rss";
/// The 401 text for a request without a valid Renard credential.
const LOGIN_REQUIRED: &str = "This Renard instance requires signing in.";

/// Routes that need no credential (exact paths).
const PUBLIC_PATHS: [&str; 11] = [
    "/healthcheck",
    "/config",
    "/login",
    "/register",
    "/ui/login",
    // An app signs in here; listing sessions checks the caller itself.
    crate::app_sessions::SESSIONS_PATH,
    // fix-login-limit: the LibreTube sync client reads /meta, then signs
    // in or registers here (both routes answer with and without the
    // trailing slash).
    "/meta",
    "/v1/account/login",
    "/v1/account/login/",
    "/v1/account/register",
    "/v1/account/register/",
];

/// Route prefixes that need no credential: the web UI's static files and
/// the signed proxy URLs.
const PUBLIC_PREFIXES: [&str; 2] = ["/ui/static/", "/proxy/"];

/// Whether `path` is served without a credential.
#[must_use]
pub fn is_public(path: &str) -> bool {
    PUBLIC_PATHS.contains(&path)
        || PUBLIC_PREFIXES
            .iter()
            .any(|prefix| path.starts_with(prefix))
}

/// The login token of a Piped feed URL (`?authToken=...`), if any.
fn query_token(query: Option<&str>) -> Option<String> {
    url::form_urlencoded::parse(query.unwrap_or_default().as_bytes())
        .find(|(name, _)| name == "authToken")
        .map(|(_, value)| value.into_owned())
        .filter(|value| !value.is_empty())
}

/// What the gate found out about a request's credentials.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Credential {
    /// A valid Renard credential.
    Valid,
    /// None, or none that is valid.
    Missing,
    /// The account database failed to answer (logged; decisions-d: a 503,
    /// not the sign-in answer of a signed-out caller).
    Unavailable,
}

/// Whether the request carries a valid Renard credential. A session found
/// here is the one the handler gets from the session memo.
async fn credential<E>(
    state: &ApiState<E>,
    path: &str,
    headers: &HeaderMap,
    query: Option<&str>,
) -> Credential {
    let Some(db) = &state.db else {
        return Credential::Missing;
    };
    // decisions-e: a feed token opens the RSS feed, and nothing else.
    if path == FEED_RSS
        && let Some(token) = query_token(query)
        && crate::feed_token::is_feed_token(&token)
    {
        return match db.feed_token_user(&auth::hash_token(&token)).await {
            Ok(Some(_)) => Credential::Valid,
            Ok(None) => Credential::Missing,
            Err(error) => {
                storage_warning("checking a feed token at the login gate", &error);
                Credential::Unavailable
            }
        };
    }
    if let Some(key) = key_from_headers(headers) {
        return match db.api_key_user_by_hash(&auth::hash_token(key)).await {
            Ok(Some(_)) => {
                state.limits.note_valid_key(key);
                Credential::Valid
            }
            Ok(None) => Credential::Missing,
            Err(error) => {
                storage_warning("checking an API key at the login gate", &error);
                Credential::Unavailable
            }
        };
    }
    let candidates = [
        cookie_token(headers),
        token_from_headers(headers),
        query_token(query),
    ];
    let mut outcome = Credential::Missing;
    for token in candidates.into_iter().flatten() {
        match crate::session_memo::session_user(db, &auth::hash_token(&token)).await {
            Ok(Some(_)) => return Credential::Valid,
            Ok(None) => {}
            Err(error) => {
                storage_warning("checking a session at the login gate", &error);
                outcome = Credential::Unavailable;
            }
        }
    }
    outcome
}

/// The gate's 503 when the account database does not answer: a short
/// page for the web UI, the JSON error body for everything else.
fn unavailable(path: &str, is_page: bool) -> Response {
    if is_page {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
            UNAVAILABLE_PAGE,
        )
            .into_response();
    }
    let mut body = json!({ "error": ACCOUNTS_UNAVAILABLE, "message": ACCOUNTS_UNAVAILABLE });
    if path.starts_with("/x/") {
        body["code"] = json!("unavailable");
    }
    (StatusCode::SERVICE_UNAVAILABLE, axum::Json(body)).into_response()
}

/// The page of [`unavailable`]: the gate answers before the web UI's
/// router, so it cannot use the UI's layout.
const UNAVAILABLE_PAGE: &str = "<!DOCTYPE html><html lang=\"en\"><head><meta charset=\"utf-8\">\
     <title>Temporarily unavailable</title></head><body><h1>Temporarily unavailable</h1>\
     <p>Accounts are temporarily unavailable. Please try again in a minute.</p></body></html>";

/// Where a refused web page sends the browser: the sign-in page, which
/// returns to the page (path and query) after signing in.
#[must_use]
pub fn sign_in_location(path_and_query: &str) -> String {
    let next: String = url::form_urlencoded::byte_serialize(path_and_query.as_bytes()).collect();
    format!("/ui/login?next={next}")
}

/// The gate middleware; the server installs it only when
/// `[accounts] login_required` is on.
pub async fn login_gate<E>(
    State(state): State<ApiState<E>>,
    request: Request,
    next: Next,
) -> Response
where
    E: Send + Sync + 'static,
{
    if request.method() == Method::OPTIONS || is_public(request.uri().path()) {
        return next.run(request).await;
    }
    let found = credential(
        &state,
        request.uri().path(),
        request.headers(),
        request.uri().query(),
    )
    .await;
    if found == Credential::Valid {
        return next.run(request).await;
    }
    let path = request.uri().path();
    let is_page = request.method() == Method::GET && (path == "/" || path.starts_with("/ui/"));
    if found == Credential::Unavailable {
        return unavailable(path, is_page);
    }
    if is_page {
        let path_and_query = request
            .uri()
            .path_and_query()
            .map_or(path, |value| value.as_str());
        return (
            StatusCode::SEE_OTHER,
            [(header::LOCATION, sign_in_location(path_and_query))],
        )
            .into_response();
    }
    let mut body = json!({ "error": LOGIN_REQUIRED, "message": LOGIN_REQUIRED });
    // The gate answers before the API router, which adds the code to the
    // `/x/` routes' other errors.
    if path.starts_with("/x/") {
        body["code"] = json!(error_code::LOGIN_REQUIRED);
    }
    (StatusCode::UNAUTHORIZED, axum::Json(body)).into_response()
}

#[cfg(test)]
#[path = "login_gate_tests.rs"]
mod login_gate_tests;
