//! Ad-free Twitch viewing in the web UI (twitch-adfree-1): the "Twitch
//! ad-free viewing" section of `/ui/settings` stores (after Twitch accepts
//! it) or removes the user's own Twitch session token. Live playback the
//! user starts is then requested as their Twitch account.

use axum::body::Bytes;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::response::Response;
use extractor::Extractor;
use maud::{Markup, html};
use uuid::Uuid;

use api::{ApiState, PeerAddr, TwitchSession, WebSession, WebSessionRejection, parse_form};

use crate::api_keys::{form_checks, render};
use crate::youtube_cookies::Notice;

/// The warning shown above the token form (wording confirmed by the owner
/// 12-09), following DECISIONS: unofficial, may break, full account
/// access, trusted instance only.
pub(crate) const RISK_WARNING: &str = "This is unofficial and may stop working at any time. \
    Your Twitch session token gives full access to your Twitch account: only paste it on an \
    instance whose operator you trust. With it, live streams you watch here are requested as \
    your Twitch account, without ads where your account has Turbo or subscribes to the \
    channel. You can remove it here at any time; signing out of Twitch everywhere also \
    invalidates it.";

fn notice_markup(notice: Option<&Notice>) -> Option<Markup> {
    notice.map(|notice| {
        let class = if notice.ok {
            "form-notice"
        } else {
            "form-error"
        };
        html! { p class=(class) role="status" { (notice.text) } }
    })
}

fn date_of(session: &TwitchSession) -> String {
    let date = session.updated_at.date();
    format!(
        "{}-{:02}-{:02}",
        date.year(),
        u8::from(date.month()),
        date.day()
    )
}

/// The section markup: `stored` is the saved token's status (`None`:
/// nothing saved), `unavailable` when it could not be read.
pub(crate) fn section_body(
    stored: Option<&TwitchSession>,
    unavailable: bool,
    csrf: &str,
    notice: Option<&Notice>,
) -> Markup {
    html! {
        section class="twitch-adfree" id="twitch-adfree" {
            h2 { "Twitch ad-free viewing" }
            p class="youtube-cookies-warning" { (RISK_WARNING) }
            @if let Some(notice) = notice_markup(notice) { (notice) }
            @if unavailable {
                p class="form-error" { "The saved token cannot be read right now." }
            } @else if let Some(stored) = stored {
                p class="twitch-adfree-status" {
                    "Saved for " strong { (stored.login) } " on " (date_of(stored)) "."
                }
                form method="post" action="/ui/settings/twitch-session/remove" hx-boost="false" {
                    input type="hidden" name="csrf" value=(csrf) ;
                    button type="submit" { "Remove token" }
                }
            }
            form class="twitch-adfree-store" method="post" action="/ui/settings/twitch-session"
                hx-boost="false" {
                input type="hidden" name="csrf" value=(csrf) ;
                p class="twitch-adfree-hint" {
                    "In a browser signed in to twitch.tv, open the developer tools, find the "
                    "site's cookies and copy the value of " code { "auth-token" } "."
                }
                label {
                    "Session token "
                    input type="password" name="token" required autocomplete="off"
                        spellcheck="false" maxlength="512" ;
                }
                button type="submit" {
                    @if stored.is_some() { "Replace token" } @else { "Save token" }
                }
            }
        }
    }
}

/// The section for `user`, or `None` when the feature is off.
pub(crate) async fn section<E>(
    state: &ApiState<E>,
    user: Uuid,
    csrf: &str,
    notice: Option<&Notice>,
) -> Option<Markup> {
    if !state.twitch_sessions.enabled() || state.db.is_none() {
        return None;
    }
    let (stored, unavailable) = match api::twitch_session_status(state, user).await {
        Ok(stored) => (stored, false),
        Err(_) => (None, true),
    };
    Some(section_body(stored.as_ref(), unavailable, csrf, notice))
}

/// The whole settings page with `notice` in this section.
async fn settings_with<E>(
    state: &ApiState<E>,
    session: &WebSession,
    user: Uuid,
    notice: Notice,
) -> Response {
    let keys = match &state.db {
        Some(db) => db.list_api_keys(user).await.unwrap_or_default(),
        None => Vec::new(),
    };
    let notices = crate::api_keys::SectionNotices {
        adfree: Some(notice),
        ..crate::api_keys::SectionNotices::default()
    };
    let sections = crate::api_keys::settings_sections(state, user, &session.csrf, notices).await;
    render(
        session,
        "Settings",
        html! { (crate::api_keys::settings_body(&keys, &session.csrf, None)) (sections) },
    )
}

/// `POST /ui/settings/twitch-session`: check the pasted token with Twitch
/// and save it.
pub async fn store_post<E>(
    state: State<ApiState<E>>,
    session: Result<WebSession, WebSessionRejection>,
    peer: PeerAddr,
    headers: HeaderMap,
    body: Bytes,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    let fields = parse_form(&String::from_utf8_lossy(&body));
    let (session, user) = match form_checks(&state, session, peer, &headers, &body, &fields).await {
        Ok(verified) => verified,
        Err(response) => return *response,
    };
    let pasted = fields.get("token").map(String::as_str).unwrap_or_default();
    let notice = match api::store_twitch_session(&state, user, pasted).await {
        Ok(stored) => Notice {
            ok: true,
            text: format!(
                "Token saved for {}. Live streams you start now are requested as that account.",
                stored.login
            ),
        },
        Err(error) => Notice {
            ok: false,
            text: error.message().to_owned(),
        },
    };
    settings_with(&state, &session, user, notice).await
}

/// `POST /ui/settings/twitch-session/remove`: forget the token.
pub async fn remove_post<E>(
    state: State<ApiState<E>>,
    session: Result<WebSession, WebSessionRejection>,
    peer: PeerAddr,
    headers: HeaderMap,
    body: Bytes,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    let fields = parse_form(&String::from_utf8_lossy(&body));
    let (session, user) = match form_checks(&state, session, peer, &headers, &body, &fields).await {
        Ok(verified) => verified,
        Err(response) => return *response,
    };
    let notice = match api::remove_twitch_session(&state, user).await {
        Ok(()) => Notice {
            ok: true,
            text: "Token removed. Live streams are requested anonymously again.".to_owned(),
        },
        Err(error) => Notice {
            ok: false,
            text: error.message().to_owned(),
        },
    };
    settings_with(&state, &session, user, notice).await
}

#[cfg(test)]
#[path = "twitch_adfree_tests.rs"]
mod tests;
