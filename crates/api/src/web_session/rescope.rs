//! fix-old-cookie: moves a session cookie of the old `Path=/ui` scope to
//! `Path=/`.
//!
//! Since fix-kept-web the session cookie is issued for the whole site, so
//! that the web player's own requests (`/streams/…`, `/x/dash/…`,
//! `/proxy/sabr/…`) carry it. That happened only at sign-in, so a browser
//! that signed in before then kept a cookie only `/ui` pages receive: its
//! pages were signed in while its player played as a guest, never through
//! the viewer's kept YouTube session.
//!
//! A browser does not say which path a cookie was set for, so every
//! signed-in HTML page re-issues the cookie at `Path=/`, with the
//! session's remaining lifetime, and expires the `/ui` copy. A request
//! carrying two session cookies (the old one beside the new) gets the old
//! one expired.

use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, header};
use axum::middleware::Next;
use axum::response::Response;
use extractor::Extractor;

use crate::client_addr::PeerAddr;
use crate::config::ApiState;

use super::session::COOKIE_NAME;
use super::tokens::{cookie_attributes, cookie_token, is_https_request, legacy_cookie_clear};

/// How many `rp_session` cookies the request carries.
fn session_cookies(headers: &HeaderMap) -> usize {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|cookie| cookie.split(';'))
        .filter(|part| {
            part.trim()
                .split_once('=')
                .is_some_and(|(name, _)| name == COOKIE_NAME)
        })
        .count()
}

/// Whether the response is a page or fragment this middleware may add a
/// cookie to: HTML, not stored by any cache, and without a cookie of the
/// handler's own (sign-in and sign-out set theirs).
fn may_set_cookie(response: &Response) -> bool {
    let headers = response.headers();
    let html = headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.starts_with("text/html"));
    let uncached = headers
        .get(header::CACHE_CONTROL)
        .and_then(|value| value.to_str().ok())
        .is_none_or(|value| value.contains("no-store"));
    html && uncached && !headers.contains_key(header::SET_COOKIE)
}

/// The middleware: see the module documentation.
pub async fn rescope_session_cookie<E>(
    State(state): State<ApiState<E>>,
    peer: PeerAddr,
    request: Request,
    next: Next,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    let get = request.method() == Method::GET;
    let count = session_cookies(request.headers());
    let token = cookie_token(request.headers());
    let secure = is_https_request(request.headers(), peer, state.limits.trust_forwarded_for());
    let mut response = next.run(request).await;
    if !get || count == 0 || !may_set_cookie(&response) {
        return response;
    }
    let mut cookies: Vec<String> = Vec::new();
    if count > 1 {
        cookies.push(legacy_cookie_clear(secure));
    } else if let (Some(token), Some(db)) = (token, state.db.as_ref()) {
        let hash = auth::hash_token(&token);
        // The page's own lookup of this request, from the memo.
        if let Ok(Some((_, session))) = crate::session_memo::session_user(db, &hash).await {
            let left = (session.expires_at - time::OffsetDateTime::now_utc()).whole_seconds();
            if left > 0 {
                cookies.push(format!(
                    "{COOKIE_NAME}={token}; {}",
                    cookie_attributes(left, secure)
                ));
                cookies.push(legacy_cookie_clear(secure));
            }
        }
    }
    for cookie in cookies {
        if let Ok(value) = HeaderValue::from_str(&cookie) {
            response.headers_mut().append(header::SET_COOKIE, value);
        }
    }
    response
}
