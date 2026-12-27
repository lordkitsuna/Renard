//! The subscription list page and the CSRF-protected subscribe and
//! unsubscribe form posts of the server-rendered UI, built on the same
//! subscription core as the JSON routes.

use std::collections::HashMap;

use axum::body::Bytes;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{Html, IntoResponse, Response};
use extractor::Extractor;
use maud::{Markup, html};

use api::PeerAddr;
use api::{
    ApiError, ApiState, SubscriptionRow, WebSession, WebSessionRejection, list_user_subscriptions,
    parse_form, request_origin_ok, sanitize_next, subscribe_user, unsubscribe_user,
    valid_channel_id, verify_csrf,
};

use crate::layout::{SessionView, layout};
use crate::subscriptions_io::subscriptions_page_body;

/// The maximum size of a form post body, in bytes (same as the session
/// routes).
const MAX_FORM_BODY: usize = 4096;
/// The 403 text for a cross-site request.
const CROSS_SITE: &str = "Cross-site request rejected.";
/// The 403 text for a missing or wrong CSRF token.
const INVALID_CSRF: &str = "Invalid CSRF token.";
/// The 413 text for an oversized form body.
const TOO_LARGE: &str = "The request body is too large.";
/// The 400 text for an invalid channel id.
const INVALID_REQUEST: &str = "Invalid request sent.";

/// A plain-text body with the given status.
pub(crate) fn text(status: StatusCode, message: &'static str) -> Response {
    (status, [(header::CONTENT_TYPE, "text/plain")], message).into_response()
}

/// `GET /ui/subscriptions`: the signed-in user's subscriptions, sorted by
/// channel name, with an unsubscribe form per row. Unsigned visitors are
/// sent to the sign-in page, and instances without an account database get
/// the same 404 as the other account features.
pub async fn subscriptions_page<E>(
    state: State<ApiState<E>>,
    session: Result<WebSession, WebSessionRejection>,
    query: Query<HashMap<String, String>>,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    let imported = crate::subscriptions_io::import_notice(&query);
    let session = match session {
        Ok(session) => session,
        Err(WebSessionRejection::NotEnabled) => return crate::pages::not_enabled_page(),
        Err(WebSessionRejection::Unauthorized) => {
            return crate::pages::redirect("/ui/login?next=/ui/subscriptions");
        }
    };
    let Some(db) = &state.db else {
        return crate::pages::not_enabled_page();
    };
    let Ok(Some((user, _))) = db.session_user(&session.token_hash).await else {
        return crate::pages::redirect("/ui/login?next=/ui/subscriptions");
    };
    let view = SessionView::from_session(&session);
    match list_user_subscriptions(db, user.id).await {
        Ok(rows) => {
            let body = subscriptions_page_body(rows, &session.csrf, imported);
            Html(layout("Subscriptions", Some(&view), "", body).into_string()).into_response()
        }
        Err(_) => (
            StatusCode::BAD_GATEWAY,
            Html(
                layout(
                    "Subscriptions",
                    Some(&view),
                    "",
                    html! {
                        h1 { "Subscriptions are temporarily unavailable" }
                        p { "Please try again in a minute." }
                    },
                )
                .into_string(),
            ),
        )
            .into_response(),
    }
}

/// The body of the subscription list page: the heading with the count and
/// one row per channel, sorted by channel name (case-insensitive), or the
/// empty hint with the search link.
pub fn subscriptions_body(rows: Vec<SubscriptionRow>, csrf: &str) -> Markup {
    if rows.is_empty() {
        return html! {
            h1 { "Subscriptions" }
            p class="sub-empty" {
                "You are not subscribed to any channel yet. "
                a href="/ui/search" { "Search for channels" }
            }
        };
    }
    let mut rows = rows;
    rows.sort_by_key(|row| row.name.to_lowercase());
    let count = rows.len();
    let rows: Vec<Markup> = rows.iter().map(|row| subscription_row(row, csrf)).collect();
    html! {
        h1 { "Subscriptions (" (count) ")" }
        p class="sub-groups-link" { a href="/ui/subscriptions/groups" { "Subscription groups" } }
        ul class="sub-list" {
            @for row in rows { (row) }
        }
    }
}

/// One row of the subscription list: the avatar (when safe), the name
/// linking the channel page with the verified mark, and the unsubscribe
/// form with the hidden channel, CSRF and next fields.
fn subscription_row(row: &SubscriptionRow, csrf: &str) -> Markup {
    let twitch = row.service == "twitch";
    let avatar = row
        .avatar_url
        .as_deref()
        .and_then(crate::card::image_src)
        .map(|src| {
            html! {
                img class="sub-avatar" src=(src) alt="" width="48" height="48" ;
            }
        });
    let verified = if row.verified {
        html! {
            span class="card-verified" title="Verified" { "✔" }
        }
    } else {
        html! {}
    };
    let unavailable = if row.gone {
        html! {
            span class="sub-unavailable" title="Deleted or terminated channel" { "Unavailable" }
        }
    } else {
        html! {}
    };
    let service_badge = if twitch {
        html! {
            span class="sub-service" { "Twitch" }
        }
    } else {
        html! {}
    };
    let live_badge = if twitch && row.live {
        html! {
            span class="sub-live" title="Live now" { "LIVE" }
        }
    } else {
        html! {}
    };
    let href = if twitch {
        let login = row.handle.as_deref().unwrap_or(&row.channel_id);
        format!("/ui/tw/{login}")
    } else {
        format!("/ui/channel/{}", row.channel_id)
    };
    html! {
        li class="sub-row" {
            @if let Some(avatar) = avatar {
                (avatar)
            }
            a class="sub-name" href=(href) {
                (row.name.clone())
                (verified)
                (unavailable)
                (service_badge)
                (live_badge)
            }
            form class="sub-unsub" method="post" action="/ui/unsubscribe" hx-boost="false" {
                input type="hidden" name="channel_id" value=(row.channel_id) ;
                @if twitch {
                    input type="hidden" name="service" value="twitch" ;
                }
                input type="hidden" name="csrf" value=(csrf) ;
                input type="hidden" name="next" value="/ui/subscriptions" ;
                button type="submit" { "Unsubscribe" }
            }
        }
    }
}

/// The channel header action slot: empty without an account database or
/// when the subscription state is unknown, the sign-in link for anonymous
/// visitors, and the CSRF-protected subscribe or unsubscribe form for the
/// signed-in user.
pub fn channel_actions(
    db_enabled: bool,
    session: Option<&SessionView>,
    channel_id: &str,
    subscribed: Option<bool>,
) -> Markup {
    if !db_enabled {
        return html! {};
    }
    let Some(view) = session else {
        return html! {
            a href=(format!("/ui/login?next=/ui/channel/{channel_id}")) { "Log in to subscribe" }
        };
    };
    let Some(subscribed) = subscribed else {
        return html! {};
    };
    let (action, label) = if subscribed {
        ("/ui/unsubscribe", "Unsubscribe")
    } else {
        ("/ui/subscribe", "Subscribe")
    };
    html! {
        form class="channel-sub" method="post" action=(action) hx-boost="false" {
            input type="hidden" name="channel_id" value=(channel_id) ;
            input type="hidden" name="csrf" value=(view.csrf) ;
            input type="hidden" name="next" value=(format!("/ui/channel/{channel_id}")) ;
            button type="submit" { (label) }
        }
    }
}

/// `POST /ui/subscribe` and `POST /ui/unsubscribe`: the shared form post of
/// both routes, with the same checks in the same order as the logout form:
/// the database, the body size, the Origin or Referer, the cookie session,
/// the constant-time CSRF match, and the channel id. A success redirects
/// to the sanitized `next` (or `/ui/`).
async fn mutate<E>(
    state: State<ApiState<E>>,
    session: Result<WebSession, WebSessionRejection>,
    peer: PeerAddr,
    headers: HeaderMap,
    body: Bytes,
    subscribe: bool,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    if state.db.is_none() {
        return crate::pages::not_enabled_page();
    }
    if body.len() > MAX_FORM_BODY {
        return text(StatusCode::PAYLOAD_TOO_LARGE, TOO_LARGE);
    }
    let trust = state.limits.trust_forwarded_for();
    if !request_origin_ok(&headers, peer, trust) {
        return text(StatusCode::FORBIDDEN, CROSS_SITE);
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
        return text(StatusCode::FORBIDDEN, INVALID_CSRF);
    };
    if !verify_csrf(&session, csrf) {
        return text(StatusCode::FORBIDDEN, INVALID_CSRF);
    };
    let Some(channel_id) = fields.get("channel_id") else {
        return ApiError::invalid_request(INVALID_REQUEST)
            .user_facing()
            .into_response();
    };
    // fix-twitch-unsub: a Twitch follow's id is Twitch's numeric user id,
    // never a YouTube `UC…` id; the YouTube check refused every Twitch
    // unsubscribe with a 400. Twitch is unsubscribe-only here.
    let is_twitch = fields.get("service").map(|s| s.as_str()) == Some("twitch");
    let valid = if is_twitch {
        !subscribe && valid_twitch_user_id(channel_id)
    } else {
        valid_channel_id(channel_id)
    };
    if !valid {
        return ApiError::invalid_request(INVALID_REQUEST)
            .user_facing()
            .into_response();
    }
    let db = state.db.as_ref().expect("the database was checked above");
    let Ok(Some((user, _))) = db.session_user(&session.token_hash).await else {
        return crate::pages::redirect("/ui/login");
    };
    let result = if is_twitch {
        db.unsubscribe(user.id, "twitch", channel_id)
            .await
            .map(|_| ())
            .map_err(|_| ApiError::unavailable("subscription storage failed").user_facing())
    } else if subscribe {
        subscribe_user(db, user.id, channel_id).await
    } else {
        unsubscribe_user(db, user.id, channel_id).await
    };
    if let Err(error) = result {
        return error.into_response();
    }
    let next = sanitize_next(
        fields
            .get("next")
            .map(|next| next.as_str())
            .unwrap_or("/ui/"),
    );
    (StatusCode::SEE_OTHER, [(header::LOCATION, next)]).into_response()
}

/// A Twitch user id as follows store it: 1-20 ASCII digits.
fn valid_twitch_user_id(id: &str) -> bool {
    (1..=20).contains(&id.len()) && id.bytes().all(|byte| byte.is_ascii_digit())
}

/// `POST /ui/subscribe`: subscribe the session user to the channel
/// (idempotent) and redirect to `next`.
pub async fn subscribe_post<E>(
    state: State<ApiState<E>>,
    session: Result<WebSession, WebSessionRejection>,
    peer: PeerAddr,
    headers: HeaderMap,
    body: Bytes,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    mutate(state, session, peer, headers, body, true).await
}

/// `POST /ui/unsubscribe`: unsubscribe the session user from the channel
/// (a no-op when not subscribed) and redirect to `next`.
pub async fn unsubscribe_post<E>(
    state: State<ApiState<E>>,
    session: Result<WebSession, WebSessionRejection>,
    peer: PeerAddr,
    headers: HeaderMap,
    body: Bytes,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    mutate(state, session, peer, headers, body, false).await
}
