//! Twitch chat sending in the web UI (twitch-send-2): the "Twitch chat"
//! section of `/ui/settings` (link through Twitch's device-code sign-in,
//! check it, unlink) and the send box under a Twitch chat panel. The steps
//! are the API crate's operations, shared with the `/x/twitch/*` routes.

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::{Html, IntoResponse, Response};
use extractor::Extractor;
use maud::{Markup, html};
use uuid::Uuid;

use api::{
    ApiState, PeerAddr, TwitchAccountView, TwitchLinkPoll, TwitchOpError, WebSession,
    WebSessionRejection, parse_form,
};

use crate::api_keys::{FormPolicy, form_checks, form_checks_with, render, session_user_id};
use crate::urlenc::url_encode;
use crate::youtube_cookies::Notice;

/// Where Twitch's device sign-in is completed when the URI Twitch gave is
/// not one of its own pages.
const DEFAULT_ACTIVATE_URI: &str = "https://www.twitch.tv/activate";
/// The largest send-box post: a 500-character message, percent-encoded
/// UTF-8, plus the CSRF field.
const MAX_SEND_BODY: usize = 8 * 1024;

/// What the Twitch section shows besides the link state.
#[derive(Default)]
pub(crate) enum TwitchPanel {
    /// The plain section, with an optional outcome line.
    #[default]
    Plain,
    /// An outcome line.
    Notice(Notice),
    /// A sign-in in progress: the code to type and where.
    Pending {
        /// The opaque link id the check form posts back.
        link_id: String,
        /// The short code.
        user_code: String,
        /// Where to type it (a Twitch page).
        uri: String,
        /// The outcome of the last check, if any.
        notice: Option<Notice>,
    },
}

/// `uri` when it is one of Twitch's own https pages, else the default
/// activation page: the link on our page never points elsewhere.
pub(crate) fn activation_uri(uri: &str) -> &str {
    let twitch_page = ["https://www.twitch.tv/", "https://id.twitch.tv/"]
        .iter()
        .any(|prefix| uri.starts_with(prefix))
        && !uri.contains(['"', '<', '>', ' ']);
    if twitch_page {
        uri
    } else {
        DEFAULT_ACTIVATE_URI
    }
}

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

/// The section markup: `account` is the linked account (`None`: not
/// linked), `unavailable` when it could not be read.
pub(crate) fn section_body(
    account: Option<&TwitchAccountView>,
    unavailable: bool,
    csrf: &str,
    panel: &TwitchPanel,
) -> Markup {
    let notice = match panel {
        TwitchPanel::Plain => None,
        TwitchPanel::Notice(notice) => Some(notice),
        TwitchPanel::Pending { notice, .. } => notice.as_ref(),
    };
    html! {
        section class="twitch-link" id="twitch" {
            h2 { "Twitch chat" }
            p class="twitch-link-hint" {
                "Link your Twitch account to write in Twitch chats from this server. "
                "Messages are sent as you; the server keeps the sign-in encrypted."
            }
            @if let Some(notice) = notice_markup(notice) { (notice) }
            @if unavailable {
                p class="form-error" { "The Twitch link cannot be read right now." }
            } @else if let Some(account) = account {
                p class="twitch-link-status" {
                    "Linked as " strong { (account.display_name) } " (" (account.login) ")."
                }
                form method="post" action="/ui/settings/twitch/unlink" hx-boost="false" {
                    input type="hidden" name="csrf" value=(csrf) ;
                    button type="submit" { "Unlink Twitch account" }
                }
            } @else if let TwitchPanel::Pending { link_id, user_code, uri, .. } = panel {
                @let uri = activation_uri(uri);
                p {
                    "On Twitch, open "
                    a href=(uri) target="_blank" rel="noopener noreferrer" { (uri) }
                    " and enter this code:"
                }
                p class="twitch-link-code" { strong { (user_code) } }
                form method="post" action="/ui/settings/twitch/check" hx-boost="false" {
                    input type="hidden" name="csrf" value=(csrf) ;
                    input type="hidden" name="link" value=(link_id) ;
                    input type="hidden" name="code" value=(user_code) ;
                    input type="hidden" name="uri" value=(uri) ;
                    button type="submit" { "I entered the code" }
                }
                form method="post" action="/ui/settings/twitch/link" hx-boost="false" {
                    input type="hidden" name="csrf" value=(csrf) ;
                    button type="submit" { "Start over" }
                }
            } @else {
                form method="post" action="/ui/settings/twitch/link" hx-boost="false" {
                    input type="hidden" name="csrf" value=(csrf) ;
                    button type="submit" { "Link Twitch account" }
                }
            }
        }
    }
}

/// The section for `user`, or `None` when this instance cannot send chat.
pub(crate) async fn section<E>(
    state: &ApiState<E>,
    user: Uuid,
    csrf: &str,
    panel: &TwitchPanel,
) -> Option<Markup> {
    if !api::twitch_chat_send_enabled(state) {
        return None;
    }
    let (account, unavailable) = match api::twitch_linked_account(state, user).await {
        Ok(account) => (account, false),
        Err(_) => (None, true),
    };
    Some(section_body(account.as_ref(), unavailable, csrf, panel))
}

/// The whole settings page with `panel` in the Twitch section.
async fn settings_with<E>(
    state: &ApiState<E>,
    session: &WebSession,
    user: Uuid,
    panel: &TwitchPanel,
) -> Response {
    let keys = match &state.db {
        Some(db) => db.list_api_keys(user).await.unwrap_or_default(),
        None => Vec::new(),
    };
    let youtube = crate::youtube_cookies::section(state, user, &session.csrf, None).await;
    let twitch = section(state, user, &session.csrf, panel).await;
    render(
        session,
        "Settings",
        html! {
            (crate::api_keys::settings_body(&keys, &session.csrf, None))
            @if let Some(youtube) = youtube { (youtube) }
            @if let Some(twitch) = twitch { (twitch) }
        },
    )
}

fn failure(error: &TwitchOpError) -> Notice {
    Notice {
        ok: false,
        text: error.message(),
    }
}

/// `POST /ui/settings/twitch/link`: start a device-code sign-in and show
/// the code.
pub async fn link_post<E>(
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
    let panel = match api::twitch_link_start(&state, user).await {
        Ok(started) => TwitchPanel::Pending {
            link_id: started.link_id,
            user_code: started.user_code,
            uri: started.verification_uri,
            notice: None,
        },
        Err(error) => TwitchPanel::Notice(failure(&error)),
    };
    settings_with(&state, &session, user, &panel).await
}

/// `POST /ui/settings/twitch/check`: advance the sign-in once.
pub async fn check_post<E>(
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
    let field = |name: &str| fields.get(name).cloned().unwrap_or_default();
    let link_id = field("link");
    let panel = match api::twitch_link_poll(&state, user, &link_id).await {
        Ok(TwitchLinkPoll::Linked(login)) => TwitchPanel::Notice(Notice {
            ok: true,
            text: format!("Linked to Twitch as {login}."),
        }),
        Ok(TwitchLinkPoll::Pending(_)) => TwitchPanel::Pending {
            link_id,
            user_code: field("code"),
            uri: field("uri"),
            notice: Some(Notice {
                ok: false,
                text: "Twitch has not seen the code yet. Enter it on Twitch, then try again."
                    .to_owned(),
            }),
        },
        Ok(TwitchLinkPoll::Expired) => TwitchPanel::Notice(Notice {
            ok: false,
            text: "The code expired. Start again.".to_owned(),
        }),
        Ok(TwitchLinkPoll::Failed) => TwitchPanel::Notice(Notice {
            ok: false,
            text: "Twitch did not link the account (denied or failed). Start again.".to_owned(),
        }),
        Err(error) => TwitchPanel::Notice(failure(&error)),
    };
    settings_with(&state, &session, user, &panel).await
}

/// `POST /ui/settings/twitch/unlink`: revoke and remove the link.
pub async fn unlink_post<E>(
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
    let notice = match api::twitch_unlink_account(&state, user).await {
        Ok(true) => Notice {
            ok: true,
            text: "Twitch account unlinked.".to_owned(),
        },
        Ok(false) => Notice {
            ok: false,
            text: "No Twitch account was linked.".to_owned(),
        },
        Err(error) => failure(&error),
    };
    settings_with(&state, &session, user, &TwitchPanel::Notice(notice)).await
}

/// The send box of a Twitch chat panel: a message field for a linked
/// viewer (`account`), else a pointer to the settings section. It posts
/// through htmx and is swapped in place, so the stream keeps playing.
pub(crate) fn send_box(
    login: &str,
    csrf: &str,
    account: Option<&TwitchAccountView>,
    notice: Option<&Notice>,
    focus: bool,
) -> Markup {
    let action = format!("/ui/tw/{}/chat", url_encode(login));
    match account {
        Some(account) => html! {
            form class="chat-send" method="post" action=(action)
                hx-post=(action) hx-target="this" hx-swap="outerHTML" {
                input type="hidden" name="csrf" value=(csrf) ;
                input type="text" name="text" required maxlength="500" autocomplete="off"
                    aria-label="Chat message" autofocus[focus]
                    placeholder=(format!("Chat as {}", account.display_name)) ;
                button type="submit" { "Chat" }
                @if let Some(notice) = notice_markup(notice) { (notice) }
            }
        },
        None => html! {
            p class="chat-send-hint" {
                a href="/ui/settings#twitch" { "Link your Twitch account" }
                " to chat."
            }
        },
    }
}

/// The send box for the signed-in `session` on the chat of `login`, or
/// `None` when this instance cannot send chat.
pub(crate) async fn page_send_box<E>(
    state: &ApiState<E>,
    session: &WebSession,
    login: &str,
) -> Option<Markup> {
    if !api::twitch_chat_send_enabled(state) {
        return None;
    }
    let user = session_user_id(state, session).await?;
    let account = api::twitch_linked_account(state, user).await.ok()?;
    Some(send_box(
        login,
        &session.csrf,
        account.as_ref(),
        None,
        false,
    ))
}

/// `POST /ui/tw/<login>/chat`: send one message. From htmx it answers with
/// the send box (empty again, with the outcome); without JavaScript it
/// returns to the channel page, or shows the error on a small page.
pub async fn send_post<E>(
    state: State<ApiState<E>>,
    session: Result<WebSession, WebSessionRejection>,
    peer: PeerAddr,
    Path(login): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    let fields = parse_form(&String::from_utf8_lossy(&body));
    let page = format!("/ui/tw/{}", url_encode(&login));
    let policy = FormPolicy {
        max_body: MAX_SEND_BODY,
        next: "/ui/settings",
    };
    let (session, user) =
        match form_checks_with(&state, session, peer, &headers, &body, &fields, policy).await {
            Ok(verified) => verified,
            Err(response) => return *response,
        };
    let text = fields.get("text").map(String::as_str).unwrap_or_default();
    let notice = match api::twitch_send_chat(&state, user, &login, text).await {
        Ok(()) => Notice {
            ok: true,
            text: "Sent.".to_owned(),
        },
        Err(error) => failure(&error),
    };
    if headers.contains_key("hx-request") {
        let account = api::twitch_linked_account(&state, user)
            .await
            .ok()
            .flatten();
        let markup = send_box(&login, &session.csrf, account.as_ref(), Some(&notice), true);
        return Html(markup.into_string()).into_response();
    }
    if notice.ok {
        return crate::pages::redirect(&page);
    }
    render(
        &session,
        "Twitch chat",
        html! {
            h1 { "Twitch chat" }
            (notice_markup(Some(&notice)).unwrap_or_default())
            p { a href=(page) { "Back to the channel" } }
        },
    )
}

#[cfg(test)]
#[path = "twitch_link_tests.rs"]
mod tests;
