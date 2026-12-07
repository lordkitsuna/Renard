//! The YouTube account section of `/ui/settings` (yt-auth-3b): the
//! owner-approved warning, the stored-cookie status, the paste form, and
//! the test and remove buttons. The operations live in the API crate
//! (shared with `/x/youtube/cookies`); the cookie itself never appears on
//! a page.

use axum::body::Bytes;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::response::Response;
use extractor::Extractor;
use maud::{Markup, html};
use uuid::Uuid;

use api::{
    ApiState, CookieOpError, MAX_COOKIE_INPUT_BYTES, PeerAddr, WebSession, WebSessionRejection,
    YouTubeAccount, YouTubeCookieTest, parse_form,
};

use crate::api_keys::{date_text, form_checks_up_to, render, settings_body};

/// The largest form post: a full paste, percent-encoded, plus the CSRF field.
const MAX_STORE_FORM_BODY: usize = MAX_COOKIE_INPUT_BYTES * 3 + 4096;

/// The smaller forms (test, remove) carry only the CSRF field.
const MAX_BUTTON_FORM_BODY: usize = 4096;

/// The risk warning, as approved by the owner (2026-12-06).
pub(crate) const RISK_WARNING: &str = "Using your own YouTube account with this server means \
requests to YouTube are made as you. YouTube may throttle or temporarily or permanently \
restrict your account for automated access, especially with heavy use. Use a dedicated or \
throwaway account if you can, keep usage modest, and remove your cookies here at any time. \
Never upload cookies for an account you care about keeping.";

/// A one-line outcome shown above the section after a form post.
pub(crate) struct Notice {
    /// Whether it reports success (styling only).
    pub ok: bool,
    /// The text (never a cookie value).
    pub text: String,
}

/// The section for `user`, or `None` when the feature is off on this
/// instance (no database or no sealing secret).
pub(crate) async fn section<E>(
    state: &ApiState<E>,
    user: Uuid,
    csrf: &str,
    notice: Option<Notice>,
) -> Option<Markup> {
    if !state.youtube_cookies.enabled() || state.db.is_none() {
        return None;
    }
    let status = api::youtube_cookie_status(state, user).await;
    let (account, unavailable) = match status {
        Ok(account) => (account, false),
        Err(_) => (None, true),
    };
    Some(section_body(account.as_ref(), unavailable, csrf, notice))
}

/// The section markup for a stored-cookie `status` (`None`: nothing stored).
pub(crate) fn section_body(
    status: Option<&YouTubeAccount>,
    unavailable: bool,
    csrf: &str,
    notice: Option<Notice>,
) -> Markup {
    html! {
        section class="youtube-cookies" {
            h2 { "YouTube account" }
            p class="youtube-cookies-warning" { (RISK_WARNING) }
            @if let Some(notice) = notice {
                p class=(if notice.ok { "form-notice" } else { "form-error" }) { (notice.text) }
            }
            @if unavailable {
                p class="form-error" {
                    "Your YouTube cookies are temporarily unavailable. Please try again in a minute."
                }
            } @else {
                (status_line(status))
            }
            form class="youtube-cookies-store" method="post" action="/ui/settings/youtube-cookies" hx-boost="false" {
                label {
                    "Cookies"
                    textarea name="cookies" rows="6" autocomplete="off" spellcheck="false"
                        placeholder="Paste a cookies.txt export or a Cookie header" {}
                }
                p class="youtube-cookies-hint" {
                    "Export them from a private window: sign in to YouTube, open "
                    code { "https://www.youtube.com/robots.txt" }
                    ", export the youtube.com cookies with a cookies.txt extension, then close the \
                     window and do not open that session again (YouTube rotates the cookies on \
                     every visit)."
                }
                input type="hidden" name="csrf" value=(csrf) ;
                button type="submit" {
                    @if status.is_some() { "Replace cookies" } @else { "Save cookies" }
                }
            }
            @if status.is_some() {
                form class="youtube-cookies-test" method="post" action="/ui/settings/youtube-cookies/test" hx-boost="false" {
                    input type="hidden" name="csrf" value=(csrf) ;
                    button type="submit" { "Test my cookies" }
                }
                form class="youtube-cookies-remove" method="post" action="/ui/settings/youtube-cookies/remove" hx-boost="false" {
                    input type="hidden" name="csrf" value=(csrf) ;
                    button type="submit" { "Remove cookies" }
                }
            }
        }
    }
}

fn status_line(status: Option<&YouTubeAccount>) -> Markup {
    let Some(account) = status else {
        return html! { p class="youtube-cookies-status" { "No cookies stored." } };
    };
    let tested = match (account.last_test_result, account.last_test_at) {
        (Some(result), Some(at)) => format!("{} (tested {}).", result_text(result), date_text(at)),
        _ => "Not tested yet.".to_owned(),
    };
    html! {
        p class="youtube-cookies-status" {
            "Cookies stored " (date_text(account.updated_at)) ". " (tested)
        }
    }
}

/// The human reading of a test verdict.
pub(crate) fn result_text(result: YouTubeCookieTest) -> &'static str {
    match result {
        YouTubeCookieTest::Working => "Working: YouTube played the test video as you",
        YouTubeCookieTest::BotCheck => {
            "Bot check: YouTube asked to confirm you are not a bot, or the cookies are no longer \
             signed in"
        }
        YouTubeCookieTest::Expired => "Expired: YouTube no longer accepts these cookies",
        YouTubeCookieTest::Invalid => {
            "Invalid: the stored cookies cannot be read; paste them again"
        }
    }
}

/// The settings page with the outcome of a cookie form post.
async fn settings_with<E>(
    state: &ApiState<E>,
    session: &WebSession,
    user: Uuid,
    notice: Notice,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    let keys = match &state.db {
        Some(db) => db.list_api_keys(user).await.unwrap_or_default(),
        None => Vec::new(),
    };
    let youtube = section(state, user, &session.csrf, Some(notice)).await;
    let twitch = crate::twitch_link::section(
        state,
        user,
        &session.csrf,
        &crate::twitch_link::TwitchPanel::Plain,
    )
    .await;
    render(
        session,
        "Settings",
        html! {
            (settings_body(&keys, &session.csrf, None))
            @if let Some(youtube) = youtube { (youtube) }
            @if let Some(twitch) = twitch { (twitch) }
        },
    )
}

fn failure(error: &CookieOpError) -> Notice {
    Notice {
        ok: false,
        text: error.message(),
    }
}

/// `POST /ui/settings/youtube-cookies`: store (or replace) the pasted cookies.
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
    let (session, user) = match form_checks_up_to(
        &state,
        session,
        peer,
        &headers,
        &body,
        &fields,
        MAX_STORE_FORM_BODY,
    )
    .await
    {
        Ok(verified) => verified,
        Err(response) => return *response,
    };
    let pasted = fields
        .get("cookies")
        .map(String::as_str)
        .unwrap_or_default();
    let notice = match api::store_youtube_cookie(&state, user, pasted).await {
        Ok(_) => Notice {
            ok: true,
            text: "Cookies saved. Use \"Test my cookies\" to check them.".to_owned(),
        },
        Err(error) => failure(&error),
    };
    settings_with(&state, &session, user, notice).await
}

/// `POST /ui/settings/youtube-cookies/test`: one rate-limited test.
pub async fn test_post<E>(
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
    let (session, user) = match form_checks_up_to(
        &state,
        session,
        peer,
        &headers,
        &body,
        &fields,
        MAX_BUTTON_FORM_BODY,
    )
    .await
    {
        Ok(verified) => verified,
        Err(response) => return *response,
    };
    let notice = match api::test_youtube_cookie(&state, user).await {
        Ok(result) => Notice {
            ok: result == YouTubeCookieTest::Working,
            text: format!("{}.", result_text(result)),
        },
        Err(error) => failure(&error),
    };
    settings_with(&state, &session, user, notice).await
}

/// `POST /ui/settings/youtube-cookies/remove`: forget the stored cookies.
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
    let (session, user) = match form_checks_up_to(
        &state,
        session,
        peer,
        &headers,
        &body,
        &fields,
        MAX_BUTTON_FORM_BODY,
    )
    .await
    {
        Ok(verified) => verified,
        Err(response) => return *response,
    };
    let notice = match api::remove_youtube_cookie(&state, user).await {
        Ok(()) => Notice {
            ok: true,
            text: "Cookies removed.".to_owned(),
        },
        Err(error) => failure(&error),
    };
    settings_with(&state, &session, user, notice).await
}

#[cfg(test)]
#[path = "youtube_cookies_tests.rs"]
mod tests;
