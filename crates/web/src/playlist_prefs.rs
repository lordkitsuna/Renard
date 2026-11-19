//! The per-playlist preferences form and the CSRF-protected form post that
//! stores the user's remember-positions flag for one playlist.

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use extractor::Extractor;
use maud::{Markup, html};

use api::PeerAddr;
use api::{
    ApiState, WebSession, WebSessionRejection, parse_form, request_origin_ok, sanitize_next,
    set_playlist_remember, verify_csrf,
};

use crate::playlist::valid_playlist_id;

/// The maximum size of a form post body, in bytes (same as the session
/// routes).
const MAX_FORM_BODY: usize = 4096;
/// The 403 text for a cross-site request.
const CROSS_SITE: &str = "Cross-site request rejected.";
/// The 403 text for a missing or wrong CSRF token.
const INVALID_CSRF: &str = "Invalid CSRF token.";
/// The 413 text for an oversized form body.
const TOO_LARGE: &str = "The request body is too large.";
/// The 400 text for an invalid playlist id or remember value.
const INVALID_REQUEST: &str = "Invalid request sent.";

/// The "Don't remember playback positions" form of the playlist page: a
/// checkbox that is checked while the stored pref says positions are not
/// remembered, with a hidden field of the opposite value so the browser
/// submits exactly `remember=0` or `remember=1` (the checkbox, being last
/// in the markup, wins when it is checked).
pub fn prefs_form(csrf: &str, playlist_id: &str, remember: bool) -> Markup {
    let opted_out = !remember;
    html! {
        form class="playlist-prefs" method="post" action=(format!("/ui/playlist/{playlist_id}/prefs")) {
            input r#type="hidden" name="csrf" value=(csrf.to_string())
            input r#type="hidden" name="remember" value="1"
            input r#type="hidden" name="next" value=(format!("/ui/playlist/{playlist_id}"))
            label {
                input r#type="checkbox" name="remember" value="0" checked [opted_out] { }
                " Don't remember playback positions for this playlist"
            }
            button r#type="submit" class="save" { "Save" }
        }
    }
}

/// `POST /ui/playlist/{id}/prefs`: store the remember-positions flag for the
/// session user's playlist, with the same checks in the same order as the
/// subscription posts: the database, the body size, the Origin or Referer,
/// the cookie session, the constant-time CSRF match, the playlist id and the
/// remember value. A success redirects to the sanitized `next` (default
/// `/ui/playlist/{id}`).
pub async fn playlist_prefs_post<E>(
    state: State<ApiState<E>>,
    session: Result<WebSession, WebSessionRejection>,
    Path(playlist_id): Path<String>,
    peer: PeerAddr,
    headers: HeaderMap,
    body: Bytes,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    if state.db.is_none() {
        return crate::pages::not_enabled_page();
    }
    if body.len() > MAX_FORM_BODY {
        return crate::subscriptions::text(StatusCode::PAYLOAD_TOO_LARGE, TOO_LARGE);
    }
    let trust = state.limits.trust_forwarded_for();
    if !request_origin_ok(&headers, peer, trust) {
        return crate::subscriptions::text(StatusCode::FORBIDDEN, CROSS_SITE);
    }
    let fields = parse_form(&String::from_utf8_lossy(&body));
    let session = match session {
        Ok(session) => session,
        Err(WebSessionRejection::NotEnabled) => return crate::pages::not_enabled_page(),
        Err(WebSessionRejection::Unauthorized) => {
            let next = sanitize_next(
                fields
                    .get("next")
                    .map(|next| next.as_str())
                    .unwrap_or("/ui/"),
            );
            return crate::pages::redirect(&format!("/ui/login?next={next}"));
        }
    };
    let Some(csrf) = fields.get("csrf") else {
        return crate::subscriptions::text(StatusCode::FORBIDDEN, INVALID_CSRF);
    };
    if !verify_csrf(&session, csrf) {
        return crate::subscriptions::text(StatusCode::FORBIDDEN, INVALID_CSRF);
    }
    if !valid_playlist_id(&playlist_id) {
        return crate::subscriptions::text(StatusCode::BAD_REQUEST, INVALID_REQUEST);
    }
    let remember = match fields.get("remember").map(|value| value.as_str()) {
        Some("1") => true,
        Some("0") => false,
        _ => {
            return crate::subscriptions::text(StatusCode::BAD_REQUEST, INVALID_REQUEST);
        }
    };
    let db = state.db.as_ref().expect("the database was checked above");
    let Ok(Some((user, _))) = db.session_user(&session.token_hash).await else {
        return crate::pages::redirect("/ui/login");
    };
    if let Err(error) = set_playlist_remember(db, &user, &playlist_id, remember).await {
        return error.into_response();
    }
    let default_next = format!("/ui/playlist/{playlist_id}");
    let next = sanitize_next(
        fields
            .get("next")
            .map(|next| next.as_str())
            .unwrap_or(&default_next),
    );
    crate::pages::redirect(next)
}
