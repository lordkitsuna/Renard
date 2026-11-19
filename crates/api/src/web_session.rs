//! The cookie-session login of the web UI under `/ui` (phase 5a).
//!
//! The token of `start_session` travels in the `rp_session` cookie, which
//! only the `/ui` routes accept; the JSON API keeps ignoring cookies.
//! Every POST under `/ui` checks the `Origin` (or `Referer` when there is
//! no Origin) header against the request host, and the mutating routes
//! additionally compare a per-session CSRF token.

use std::collections::HashMap;

use axum::Router;
use axum::body::Bytes;
use axum::extract::{FromRequestParts, Request, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::middleware::{Next, from_fn};
use axum::response::{IntoResponse, Json, Response};
use axum::routing::{get, post};
use extractor::Extractor;
use serde::Serialize;
use serde_json::json;

use crate::accounts::{LoginOutcome, perform_login};
use crate::api_error::ApiError;
use crate::client_addr::{self, PeerAddr};
use crate::config::ApiState;

/// The name of the session cookie.
pub const COOKIE_NAME: &str = "rp_session";
/// The maximum body of a form POST under `/ui`.
const MAX_FORM_BODY: usize = 4096;
const NOT_ENABLED: &str = "Accounts are not enabled on this instance.";
const TOO_LARGE: &str = "The request body is too large.";
const CROSS_SITE: &str = "Cross-site request rejected.";
const INVALID_CSRF: &str = "Invalid CSRF token.";
const LOGIN_LIMITED: &str = "Too many login attempts. Try again later.";
const CSP: &str = "default-src 'self'; img-src 'self' data: https:; \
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
}

/// The rejection of [`WebSession`]: the 404 of an instance without an
/// account database, else the 401 of a request without a valid cookie.
#[derive(Debug)]
pub enum WebSessionRejection {
    /// The instance has no account database.
    NotEnabled,
    /// The request carries no valid `rp_session` cookie.
    Unauthorized,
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
        }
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
        let Some(db) = &state.db else {
            return Err(WebSessionRejection::NotEnabled);
        };
        let Some(token) = cookie_token(&parts.headers) else {
            return Err(WebSessionRejection::Unauthorized);
        };
        let hash = auth::hash_token(&token);
        let (user, _session) = db
            .session_user(&hash)
            .await
            .map_err(|_| WebSessionRejection::Unauthorized)?
            .ok_or(WebSessionRejection::Unauthorized)?;
        Ok(Self {
            csrf: csrf_token(&token),
            token_hash: hash,
            username: user.username,
        })
    }
}

/// The per-session CSRF token: the hex of
/// `sha256("rustpiped-csrf-v1:" + session_token)`.
pub fn csrf_token(session_token: &str) -> String {
    let digest = auth::hash_token(&format!("rustpiped-csrf-v1:{session_token}"));
    hex_encode(&digest)
}

/// The lowercase hex of a byte slice.
fn hex_encode(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut hex = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        hex.push(DIGITS[usize::from(byte >> 4)] as char);
        hex.push(DIGITS[usize::from(byte & 0x0f)] as char);
    }
    hex
}

/// Whether `provided` matches the session's CSRF token, in constant time.
pub fn verify_csrf(session: &WebSession, provided: &str) -> bool {
    constant_time_eq(session.csrf.as_bytes(), provided.as_bytes())
}

/// The constant-time equality of two byte slices (same length first).
fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut difference = 0u8;
    for (a, b) in left.iter().zip(right.iter()) {
        difference |= a ^ b;
    }
    difference == 0
}

/// Whether a cookie value is exactly 64 lowercase hex characters.
pub fn is_valid_token(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(is_hex_digit)
}

/// Whether the request's `Cookie` header carries exactly one `rp_session`
/// value and it is a valid token; anything else is treated as signed out.
pub fn cookie_token(headers: &HeaderMap) -> Option<String> {
    let cookie = headers.get(header::COOKIE)?.to_str().ok()?;
    let mut occurrences = 0;
    let mut token: Option<&str> = None;
    for part in cookie.split(';') {
        let Some((name, value)) = part.trim().split_once('=') else {
            continue;
        };
        if name == COOKIE_NAME {
            occurrences += 1;
            token = Some(value.trim());
        }
    }
    let token = token?;
    if occurrences != 1 || !is_valid_token(token) {
        return None;
    }
    Some(token.to_string())
}

/// The `Set-Cookie` attribute string of the session cookie; `Secure` is
/// added only when the request arrived over https through a trusted
/// proxy (see [`is_https_request`]).
pub fn cookie_attributes(ttl_secs: i64, secure: bool) -> String {
    let mut attributes = format!("HttpOnly; SameSite=Lax; Path=/ui; Max-Age={}", ttl_secs);
    if secure {
        attributes.push_str("; Secure");
    }
    attributes
}

/// Whether the peer is a trusted local proxy under the instance's
/// settings: the unix socket and loopback always are; the
/// `trust_forwarded_for` setting adds non-loopback TCP peers. The rule
/// itself lives only in [`client_addr::resolve`].
fn trusted_peer(peer: PeerAddr, trust_extra: bool) -> bool {
    client_addr::resolve(peer.0, &HeaderMap::new(), trust_extra).via_proxy
}

/// Whether the request arrived over https: `X-Forwarded-Proto: https`
/// from a trusted local proxy only.
pub fn is_https_request(headers: &HeaderMap, peer: PeerAddr, trust_extra: bool) -> bool {
    let forwarded = headers
        .get("x-forwarded-proto")
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.eq_ignore_ascii_case("https"));
    forwarded && trusted_peer(peer, trust_extra)
}

/// The host the request is seen under: `X-Forwarded-Host` when the peer
/// is a trusted local proxy, else the `Host` header.
fn request_host(headers: &HeaderMap, peer: PeerAddr, trust_extra: bool) -> Option<String> {
    if let Some(host) = forwarded_host(headers, peer, trust_extra) {
        return Some(host);
    }
    let host = headers.get(header::HOST)?.to_str().ok()?.trim();
    if host.is_empty() {
        None
    } else {
        Some(host.to_string())
    }
}

/// The first entry of the `X-Forwarded-Host` header, trusted only from a
/// trusted local proxy.
fn forwarded_host(headers: &HeaderMap, peer: PeerAddr, trust_extra: bool) -> Option<String> {
    headers
        .get("x-forwarded-host")
        .filter(|_| trusted_peer(peer, trust_extra))?
        .to_str()
        .ok()?
        .split(',')
        .map(str::trim)
        .find(|entry| !entry.is_empty())
        .map(str::to_owned)
}

/// Whether the request's `Origin` (or `Referer` when there is no Origin)
/// carries the request host: scheme+host[:port] equal, case-insensitively.
pub fn request_origin_ok(headers: &HeaderMap, peer: PeerAddr, trust_extra: bool) -> bool {
    let Some(host) = request_host(headers, peer, trust_extra) else {
        return false;
    };
    let Some(value) = headers
        .get(header::ORIGIN)
        .or_else(|| headers.get(header::REFERER))
        .and_then(|value| value.to_str().ok())
    else {
        return false;
    };
    let Some((scheme, authority)) = split_origin(value) else {
        return false;
    };
    let web_scheme = scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https");
    web_scheme && authority.eq_ignore_ascii_case(&host)
}

/// `scheme://authority[/path]` into its scheme and authority (host and
/// optional port); `None` without a scheme, an empty scheme or authority,
/// or an opaque origin like `null`.
fn split_origin(value: &str) -> Option<(&str, &str)> {
    let (scheme, rest) = value.split_once("://")?;
    if scheme.is_empty() {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next()?.trim();
    if authority.is_empty() {
        return None;
    }
    Some((scheme, authority))
}

/// The `next` value to redirect to after login: only a path starting with
/// `/ui/` that contains no `//`, backslash, `:`, control character, or
/// `..`; anything else redirects to `/ui/`.
pub fn sanitize_next(next: &str) -> &str {
    let safe = next.starts_with("/ui/")
        && !next.contains("//")
        && !next.contains('\\')
        && !next.contains(':')
        && !next.contains("..")
        && next.chars().all(|c| !c.is_control());
    if safe { next } else { "/ui/" }
}

/// The fields of an `application/x-www-form-urlencoded` body: `&`-separated
/// `name=value` pairs, percent-escaped and with `+` as a space.
pub fn parse_form(body: &str) -> HashMap<String, String> {
    let mut fields = HashMap::new();
    for pair in body.split('&') {
        let Some((name, value)) = pair.split_once('=') else {
            continue;
        };
        fields.insert(percent_decode(name), percent_decode(value));
    }
    fields
}

/// Percent-decode one field (name or value): `+` becomes a space, a broken
/// escape keeps its bytes, and the result is UTF-8-lossy.
fn percent_decode(field: &str) -> String {
    let bytes = field.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                decoded.push(b' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len()
                && is_hex_digit(bytes[index + 1].to_ascii_lowercase())
                && is_hex_digit(bytes[index + 2].to_ascii_lowercase()) =>
            {
                let high = bytes[index + 1].to_ascii_lowercase();
                let low = bytes[index + 2].to_ascii_lowercase();
                decoded.push(hex_value(high) * 16 + hex_value(low));
                index += 3;
            }
            byte => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

/// Whether the byte is a lowercase hex digit.
fn is_hex_digit(byte: u8) -> bool {
    matches!(byte, b'0'..=b'9' | b'a'..=b'f')
}

/// The value of a lowercase hex digit; non-digits map to zero.
fn hex_value(byte: u8) -> u8 {
    match byte {
        b'0'..=b'9' => byte - b'0',
        b'a'..=b'f' => byte - b'a' + 10,
        _ => 0,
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
                [(header::SET_COOKIE, cookie.as_str())],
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
    };
    let fields = parse_form(&String::from_utf8_lossy(&body));
    let Some(csrf) = fields.get("csrf") else {
        return text(StatusCode::FORBIDDEN, INVALID_CSRF);
    };
    if !verify_csrf(&session, csrf) {
        return text(StatusCode::FORBIDDEN, INVALID_CSRF);
    };
    let db = state.db.as_ref().expect("the database was checked above");
    let cleared = format!(
        "{}={}; {}",
        COOKIE_NAME,
        "",
        cookie_attributes(0, is_https_request(&headers, peer, trust))
    );
    // `Ok(false)` means the session row is already gone (for example a second
    // logout from another tab): the user is signed out either way.
    if db.delete_session(&session.token_hash).await.is_err() {
        return ApiError::unavailable("session deletion failed")
            .user_facing()
            .into_response();
    }
    (
        StatusCode::SEE_OTHER,
        [(header::LOCATION, "/ui/login")],
        [(header::SET_COOKIE, cleared.as_str())],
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

#[cfg(test)]
#[path = "web_session_tests.rs"]
mod tests;
