//! The "RSS feed" section of `/ui/settings` (decisions-e): the feed's RSS
//! link carries a read-only feed token, never the session token. Only the
//! token's hash is stored, so the link is shown once, right after it is
//! made; making a new one stops the old link, and it can be turned off.

use axum::body::Bytes;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::response::Response;
use extractor::Extractor;
use maud::{Markup, html};
use time::OffsetDateTime;
use uuid::Uuid;

use api::{ApiState, PeerAddr, WebSession, WebSessionRejection, parse_form};

use crate::api_keys::form_checks;
use crate::youtube_cookies::Notice;

/// What the section shows after one of its forms: nothing, a just-made
/// link (shown this once), or an outcome line.
#[derive(Default)]
pub(crate) enum FeedPanel {
    /// The plain section.
    #[default]
    Plain,
    /// The feed URL of the token just made.
    Created(String),
    /// The outcome of a form.
    Notice(Notice),
}

/// The section for `user`, or `None` without an account database.
pub(crate) async fn section<E>(
    state: &ApiState<E>,
    user: Uuid,
    csrf: &str,
    panel: &FeedPanel,
) -> Option<Markup> {
    let db = state.db.as_ref()?;
    let (created, unavailable) = match api::feed_token_created(db, user).await {
        Ok(created) => (created, false),
        Err(_) => (None, true),
    };
    Some(section_body(created, unavailable, csrf, panel))
}

/// The section markup: `created` is when the current token was made
/// (`None`: no link yet), `unavailable` when that could not be read.
pub(crate) fn section_body(
    created: Option<OffsetDateTime>,
    unavailable: bool,
    csrf: &str,
    panel: &FeedPanel,
) -> Markup {
    let exists = created.is_some() || matches!(panel, FeedPanel::Created(_));
    html! {
        section class="feed-rss" id="feed-rss" {
            h2 { "RSS feed" }
            p class="feed-rss-hint" {
                "A link to your feed for RSS readers. It opens only the feed, "
                "not your account; anyone with the link can read your feed."
            }
            @match panel {
                FeedPanel::Created(url) => {
                    p class="form-notice" role="status" {
                        "Your RSS link. It is shown only once: copy it now."
                    }
                    pre class="api-keys-value feed-rss-url" { code { (url) } }
                }
                FeedPanel::Notice(notice) => {
                    p class=(if notice.ok { "form-notice" } else { "form-error" }) role="status" {
                        (notice.text)
                    }
                }
                FeedPanel::Plain => {}
            }
            @if unavailable {
                p class="form-error" { "The RSS link cannot be read right now." }
            } @else if let Some(created) = created {
                @if !matches!(panel, FeedPanel::Created(_)) {
                    p class="feed-rss-status" {
                        "You have an RSS link, made " (crate::api_keys::date_text(created)) "."
                    }
                }
            }
            form class="feed-rss-create" method="post" action="/ui/settings/feed-token"
                hx-boost="false" {
                input type="hidden" name="csrf" value=(csrf) ;
                button type="submit" {
                    @if exists { "Make a new link (the old one stops working)" }
                    @else { "Make an RSS link" }
                }
            }
            @if exists {
                form class="feed-rss-remove" method="post"
                    action="/ui/settings/feed-token/remove" hx-boost="false" {
                    input type="hidden" name="csrf" value=(csrf) ;
                    button type="submit" { "Turn the link off" }
                }
            }
        }
    }
}

/// The whole settings page with `panel` in this section.
async fn settings_with<E>(
    state: &ApiState<E>,
    session: &WebSession,
    user: Uuid,
    panel: FeedPanel,
) -> Response {
    let notices = crate::api_keys::SectionNotices {
        feed: panel,
        ..crate::api_keys::SectionNotices::default()
    };
    crate::api_keys::settings_after_post(state, session, user, notices).await
}

/// `POST /ui/settings/feed-token`: make a new feed token (the old link
/// stops working) and show its link once.
pub async fn create_post<E>(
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
    let panel = match api::rotate_feed_token(db, user).await {
        Ok(made) => FeedPanel::Created(api::feed_rss_url(&state.public_url, &made.token)),
        Err(_) => FeedPanel::Notice(Notice {
            ok: false,
            text: "The RSS link could not be made. Please try again.".to_owned(),
        }),
    };
    settings_with(&state, &session, user, panel).await
}

/// `POST /ui/settings/feed-token/remove`: turn the RSS link off.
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
    let Some(db) = &state.db else {
        return crate::pages::not_enabled_page();
    };
    let notice = match api::remove_feed_token(db, user).await {
        Ok(_) => Notice {
            ok: true,
            text: "The RSS link is off.".to_owned(),
        },
        Err(_) => Notice {
            ok: false,
            text: "The RSS link could not be turned off. Please try again.".to_owned(),
        },
    };
    settings_with(&state, &session, user, FeedPanel::Notice(notice)).await
}

#[cfg(test)]
#[path = "feed_link_tests.rs"]
mod tests;
