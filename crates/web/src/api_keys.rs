//! The settings page with its API keys section: the key list, the
//! create form, the once-shown new key, and a revoke form per key. The
//! cookie session and the CSRF checks follow the other account pages;
//! the keys themselves are minted by the API crate.

use std::collections::HashMap;

use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use extractor::Extractor;
use maud::{Markup, html};
use time::OffsetDateTime;
use uuid::Uuid;

use api::PeerAddr;
use api::{
    ApiKey, ApiState, WebSession, WebSessionRejection, new_api_key, parse_form, request_origin_ok,
    verify_csrf,
};

use crate::layout::{SessionView, layout};

/// The maximum size of a form post body, in bytes (same as the session
/// routes).
const MAX_FORM_BODY: usize = 4096;
/// The 403 text for a cross-site request.
const CROSS_SITE: &str = "Cross-site request rejected.";
/// The 403 text for a missing or wrong CSRF token.
const INVALID_CSRF: &str = "Invalid CSRF token.";
/// The 413 text for an oversized form body.
const TOO_LARGE: &str = "The request body is too large.";
/// How many keys a single user may keep (mirrors the API limit).
const MAX_KEYS_PER_USER: i64 = 20;
/// The longest allowed display name of a key (mirrors the API limit).
const MAX_NAME_LEN: usize = 64;
/// The name the create form is missing.
const NAME_HINT: &str = "Give the key a short name (up to 64 characters).";
/// The message beyond the per-user key cap.
pub(crate) const CAP_MESSAGE: &str = "You can keep at most 20 API keys. Revoke one first.";
/// The message when the key storage failed.
const SETTINGS_UNAVAILABLE: &str =
    "The API keys are temporarily unavailable. Please try again in a minute.";

/// `GET /ui/settings`: the signed-in user's settings with the API keys
/// section. Unsigned visitors are sent to the sign-in page, and
/// instances without an account database get the same 404 as the other
/// account features.
pub async fn settings_page<E>(
    state: State<ApiState<E>>,
    session: Result<WebSession, WebSessionRejection>,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    let session = match session {
        Ok(session) => session,
        Err(WebSessionRejection::Unavailable) => return crate::pages::unavailable_page(),
        Err(WebSessionRejection::NotEnabled) => return crate::pages::not_enabled_page(),
        Err(WebSessionRejection::Unauthorized) => {
            return crate::pages::redirect("/ui/login?next=/ui/settings");
        }
    };
    let Some(user) = session_user_id(&state, &session).await else {
        return crate::pages::redirect("/ui/login?next=/ui/settings");
    };
    let Some(db) = &state.db else {
        return crate::pages::not_enabled_page();
    };
    let (keys, error) = match db.list_api_keys(user).await {
        Ok(keys) => (keys, None),
        Err(_) => (Vec::new(), Some(SETTINGS_UNAVAILABLE)),
    };
    let sections = settings_sections(&state, user, &session.csrf, SectionNotices::default()).await;
    render(
        &session,
        "Settings",
        settings_page_body(&keys, &session.csrf, error, &sections),
    )
}

/// The outcome lines of the account sections above the API keys, for the
/// page answering that section's form.
#[derive(Default)]
pub(crate) struct SectionNotices {
    /// The preferences section.
    pub prefs: Option<crate::youtube_cookies::Notice>,
    /// The YouTube account section.
    pub youtube: Option<crate::youtube_cookies::Notice>,
    /// The Twitch chat section.
    pub twitch: crate::twitch_link::TwitchPanel,
    /// The Twitch ad-free section.
    pub adfree: Option<crate::youtube_cookies::Notice>,
    /// The RSS feed link section.
    pub feed: crate::feed_link::FeedPanel,
}

/// The account sections above the API keys, each shown only when this
/// instance offers it: preferences, YouTube account, Twitch chat, Twitch
/// ad-free, the RSS feed link.
pub(crate) async fn settings_sections<E>(
    state: &ApiState<E>,
    user: Uuid,
    csrf: &str,
    notices: SectionNotices,
) -> Markup {
    let prefs = crate::preferences::section(state, user, csrf, notices.prefs.as_ref()).await;
    let youtube = crate::youtube_cookies::section(state, user, csrf, notices.youtube).await;
    let twitch = crate::twitch_link::section(state, user, csrf, &notices.twitch).await;
    let adfree = crate::twitch_adfree::section(state, user, csrf, notices.adfree.as_ref()).await;
    let feed = crate::feed_link::section(state, user, csrf, &notices.feed).await;
    let admin = api::user_is_admin(state, user).await;
    html! {
        @if let Some(prefs) = prefs { (prefs) }
        @if let Some(youtube) = youtube { (youtube) }
        @if let Some(twitch) = twitch { (twitch) }
        @if let Some(adfree) = adfree { (adfree) }
        @if let Some(feed) = feed { (feed) }
        @if admin {
            p class="admin-link" { a href="/ui/admin" { "Instance overview (admin)" } }
        }
    }
}

/// The whole settings page answering one section's form post, with
/// `notices` in their sections. A key list that cannot be read says so
/// instead of reading as "no keys".
pub(crate) async fn settings_after_post<E>(
    state: &ApiState<E>,
    session: &WebSession,
    user: Uuid,
    notices: SectionNotices,
) -> Response {
    let (keys, error) = match &state.db {
        Some(db) => match db.list_api_keys(user).await {
            Ok(keys) => (keys, None),
            Err(_) => (Vec::new(), Some(SETTINGS_UNAVAILABLE)),
        },
        None => (Vec::new(), None),
    };
    let sections = settings_sections(state, user, &session.csrf, notices).await;
    render(
        session,
        "Settings",
        settings_page_body(&keys, &session.csrf, error, &sections),
    )
}

/// `POST /ui/settings/api-keys`: create a key and show it once on the
/// result page. Over the cap or without a usable name, the settings page
/// again with the reason.
pub async fn api_key_create_post<E>(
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
    let name = fields
        .get("name")
        .map(|name| name.trim().to_string())
        .unwrap_or_default();
    if name.is_empty() || name.chars().count() > MAX_NAME_LEN {
        return settings_message(&session, NAME_HINT);
    }
    let Some(db) = &state.db else {
        return crate::pages::not_enabled_page();
    };
    let count = match db.count_api_keys(user).await {
        Ok(count) => count,
        Err(_) => {
            return settings_message(&session, SETTINGS_UNAVAILABLE);
        }
    };
    if count >= MAX_KEYS_PER_USER {
        return settings_message(&session, CAP_MESSAGE);
    }
    let minted = match new_api_key() {
        Ok(minted) => minted,
        Err(_) => {
            return settings_message(
                &session,
                "The key could not be generated. Please try again.",
            );
        }
    };
    if db
        .create_api_key(user, &name, &minted.hash, &minted.prefix)
        .await
        .is_err()
    {
        return settings_message(&session, "The key could not be stored. Please try again.");
    }
    // A key just stored is valid: its requests get its own rate bucket.
    state.limits.note_valid_key(&minted.key);
    render(&session, "Settings", created_body(&name, &minted.key))
}

/// `POST /ui/settings/api-keys/revoke`: revoke one of the session user's
/// own keys and redirect back to the settings page (an unknown id or
/// another user's key is a silent no-op, like the API's 404).
pub async fn api_key_revoke_post<E>(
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
    let Some(db) = &state.db else {
        return crate::pages::not_enabled_page();
    };
    // A key that is still valid must not read as revoked: a failed
    // delete says so instead of returning to the list.
    if let Some(id) = fields.get("key_id").and_then(|id| id.parse::<i64>().ok())
        && db.delete_api_key(user, id).await.is_err()
    {
        return settings_message(&session, SETTINGS_UNAVAILABLE);
    }
    crate::pages::redirect("/ui/settings")
}

/// The checks every settings form post runs, in the same order as the
/// other account form posts: body size, Origin or Referer, the cookie
/// session, the constant-time CSRF match, and a still-existing user.
// The response error is boxed: only the error path builds one, and the
// boxed variant keeps the success return small (clippy::result_large_err).
pub(crate) async fn form_checks<E>(
    state: &ApiState<E>,
    session: Result<WebSession, WebSessionRejection>,
    peer: PeerAddr,
    headers: &HeaderMap,
    body: &Bytes,
    fields: &HashMap<String, String>,
) -> Result<(WebSession, Uuid), Box<Response>>
where
    E: Extractor + Send + Sync + 'static,
{
    form_checks_up_to(state, session, peer, headers, body, fields, MAX_FORM_BODY).await
}

/// [`form_checks`] with a larger body allowance (the YouTube cookie paste).
pub(crate) async fn form_checks_up_to<E>(
    state: &ApiState<E>,
    session: Result<WebSession, WebSessionRejection>,
    peer: PeerAddr,
    headers: &HeaderMap,
    body: &Bytes,
    fields: &HashMap<String, String>,
    max_body: usize,
) -> Result<(WebSession, Uuid), Box<Response>>
where
    E: Extractor + Send + Sync + 'static,
{
    let policy = FormPolicy {
        max_body,
        next: "/ui/settings",
    };
    form_checks_with(state, session, peer, headers, body, fields, policy).await
}

/// The per-form part of the form-post checks.
#[derive(Debug, Clone, Copy)]
pub(crate) struct FormPolicy<'a> {
    /// The largest accepted body, in bytes.
    pub max_body: usize,
    /// The fixed same-site page an unsigned visitor returns to after
    /// signing in.
    pub next: &'a str,
}

/// [`form_checks_up_to`] with the sign-in return page of `policy`.
pub(crate) async fn form_checks_with<E>(
    state: &ApiState<E>,
    session: Result<WebSession, WebSessionRejection>,
    peer: PeerAddr,
    headers: &HeaderMap,
    body: &Bytes,
    fields: &HashMap<String, String>,
    policy: FormPolicy<'_>,
) -> Result<(WebSession, Uuid), Box<Response>>
where
    E: Extractor + Send + Sync + 'static,
{
    let FormPolicy { max_body, next } = policy;
    if body.len() > max_body {
        return Err(Box::new(crate::subscriptions::text(
            StatusCode::PAYLOAD_TOO_LARGE,
            TOO_LARGE,
        )));
    }
    let trust = state.limits.trust_forwarded_for();
    if !request_origin_ok(headers, peer, trust) {
        return Err(Box::new(crate::subscriptions::text(
            StatusCode::FORBIDDEN,
            CROSS_SITE,
        )));
    }
    let session = match session {
        Ok(session) => session,
        Err(WebSessionRejection::Unavailable) => {
            return Err(Box::new(crate::pages::unavailable_page()));
        }
        Err(WebSessionRejection::NotEnabled) => {
            return Err(Box::new(crate::pages::not_enabled_page()));
        }
        Err(WebSessionRejection::Unauthorized) => {
            return Err(Box::new(crate::pages::redirect(&format!(
                "/ui/login?next={next}"
            ))));
        }
    };
    let Some(csrf) = fields.get("csrf") else {
        return Err(Box::new(crate::subscriptions::text(
            StatusCode::FORBIDDEN,
            INVALID_CSRF,
        )));
    };
    if !verify_csrf(&session, csrf) {
        return Err(Box::new(crate::subscriptions::text(
            StatusCode::FORBIDDEN,
            INVALID_CSRF,
        )));
    }
    let Some(user) = session_user_id(state, &session).await else {
        return Err(Box::new(crate::pages::redirect(&format!(
            "/ui/login?next={next}"
        ))));
    };
    Ok((session, user))
}

/// The id of the user behind the cookie session; `None` without an account
/// database. The session was checked when it was extracted (decisions-d:
/// no second lookup).
pub(crate) async fn session_user_id<E>(state: &ApiState<E>, session: &WebSession) -> Option<Uuid> {
    state.db.as_ref()?;
    Some(session.user_id)
}

/// The settings page re-rendered with one error message.
fn settings_message(session: &WebSession, message: &'static str) -> Response {
    render(
        session,
        "Settings",
        settings_body(&[], &session.csrf, Some(message)),
    )
}

/// The page shell for the settings views.
pub(crate) fn render(session: &WebSession, title: &str, body: Markup) -> Response {
    let view = SessionView::from_session(session);
    Html(layout(title, Some(&view), "", body).into_string()).into_response()
}

/// The settings page body: the heading, the error message (when any),
/// the key list, and the create form.
pub(crate) fn settings_body(keys: &[ApiKey], csrf: &str, error: Option<&'static str>) -> Markup {
    html! {
        h1 { "Settings" }
        @if let Some(error) = error {
            p class="form-error" { (error) }
        }
        (keys_section(keys, csrf))
    }
}

/// The full settings page body (ux-5): the heading, then `sections`
/// (preferences first, the account sections after them), then the API
/// keys, which only API clients need.
pub(crate) fn settings_page_body(
    keys: &[ApiKey],
    csrf: &str,
    error: Option<&'static str>,
    sections: &Markup,
) -> Markup {
    html! {
        h1 { "Settings" }
        @if let Some(error) = error {
            p class="form-error" { (error) }
        }
        (sections)
        (keys_section(keys, csrf))
    }
}

/// The API keys section: the list, the hint and the create form.
fn keys_section(keys: &[ApiKey], csrf: &str) -> Markup {
    let list = if keys.is_empty() {
        html! {
            p class="api-keys-empty" { "You have no API keys yet." }
        }
    } else {
        let rows: Vec<Markup> = keys.iter().map(|key| key_row(key, csrf)).collect();
        html! {
            ul class="api-keys-list" {
                @for row in rows { (row) }
            }
        }
    };
    html! {
        section class="api-keys" {
            h2 { "API keys" }
            p class="api-keys-hint" {
                "API keys authenticate clients with "
                code { "Authorization: Key <key>" }
                " instead of a login token, and each key has its own rate limit."
            }
            (list)
            form class="api-keys-create" method="post" action="/ui/settings/api-keys" hx-boost="false" {
                label {
                    "Name"
                    input type="text" name="name" maxlength=(MAX_NAME_LEN) autocomplete="off" ;
                }
                input type="hidden" name="csrf" value=(csrf) ;
                button type="submit" { "Create key" }
            }
        }
    }
}

/// One key row: name, display prefix, dates, and the revoke form.
fn key_row(key: &ApiKey, csrf: &str) -> Markup {
    let last_used = match key.last_used_at {
        Some(at) => date_text(at),
        None => "never".to_string(),
    };
    html! {
        li class="api-keys-row" {
            span class="api-keys-name" { (key.name.clone()) }
            code class="api-keys-prefix" { (key.prefix.clone()) "…" }
            span class="api-keys-meta" {
                "Created " (date_text(key.created_at)) " · Last used " (last_used)
            }
            form class="api-keys-revoke" method="post" action="/ui/settings/api-keys/revoke" hx-boost="false" {
                input type="hidden" name="key_id" value=(key.id) ;
                input type="hidden" name="csrf" value=(csrf) ;
                button type="submit" { "Revoke" }
            }
        }
    }
}

/// The create result: the full key once, with the warning and the way
/// back to the settings page.
pub(crate) fn created_body(name: &str, key: &str) -> Markup {
    html! {
        h1 { "Settings" }
        section class="api-keys api-keys-created" {
            h2 { ("Key created: ") (name) }
            p class="api-keys-warning" {
                "This key is shown only once. Copy it now; it cannot be shown again."
            }
            pre class="api-keys-value" { code { (key) } }
            p {
                a href="/ui/settings" { "Back to settings" }
            }
        }
    }
}

/// The date and time of a key, UTC, minute precision.
pub(crate) fn date_text(at: OffsetDateTime) -> String {
    let date = at.date();
    let time = at.time();
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02} UTC",
        date.year(),
        u8::from(date.month()),
        date.day(),
        time.hour(),
        time.minute()
    )
}
