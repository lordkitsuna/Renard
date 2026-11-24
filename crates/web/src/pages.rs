//! The routes of the web UI: the home page, the sign-in page, and the
//! embedded stylesheet.

use std::collections::HashMap;

use axum::Router;
use axum::extract::{DefaultBodyLimit, Query};
use axum::http::{StatusCode, header};
use axum::middleware::from_fn;
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use extractor::Extractor;
use maud::{Markup, html};

use api::{ApiState, WebSession, WebSessionRejection, sanitize_next, security_headers};

use crate::layout::{SessionView, layout};

/// The router of the web UI: `GET /ui/`, `GET /ui/login`, and the embedded
/// stylesheet, with the same security headers as the session routes.
pub fn router<E>(state: ApiState<E>) -> Router
where
    E: Extractor + Send + Sync + 'static,
{
    Router::new()
        .route("/ui/", get(home))
        .route("/ui/login", get(login))
        .route("/ui/search", get(crate::search::search_page))
        .route("/ui/search/more", get(crate::search::search_more))
        .route("/ui/feed", get(crate::feed::feed_page))
        .route("/ui/feed/more", get(crate::feed::feed_more))
        .route("/ui/channel/{id}", get(crate::channel::channel_page))
        .route("/ui/channel/{id}/more", get(crate::channel::channel_more))
        .route(
            "/ui/subscriptions",
            get(crate::subscriptions::subscriptions_page),
        )
        .route("/ui/subscribe", post(crate::subscriptions::subscribe_post))
        .route(
            "/ui/unsubscribe",
            post(crate::subscriptions::unsubscribe_post),
        )
        .route("/ui/history", post(crate::history::history_post))
        .route(
            "/ui/subscriptions/export",
            get(crate::subscriptions_io::export_page),
        )
        .route(
            "/ui/subscriptions/import",
            post(crate::subscriptions_io::import_post).route_layer(DefaultBodyLimit::max(
                api::sub_formats::MAX_IMPORT_BYTES + 16 * 1024,
            )),
        )
        .route("/ui/settings", get(crate::api_keys::settings_page))
        .route(
            "/ui/settings/api-keys",
            post(crate::api_keys::api_key_create_post),
        )
        .route(
            "/ui/settings/api-keys/revoke",
            post(crate::api_keys::api_key_revoke_post),
        )
        .route(
            "/ui/import/twitch",
            post(crate::subscriptions_io::twitch_import_post),
        )
        .route("/ui/playlist/{id}", get(crate::playlist::playlist_page))
        .route(
            "/ui/playlist/{id}/more",
            get(crate::playlist::playlist_more),
        )
        .route(
            "/ui/playlist/{id}/prefs",
            post(crate::playlist_prefs::playlist_prefs_post),
        )
        .route("/ui/watch", get(crate::watch::watch_page))
        .route("/ui/watch/comments", get(crate::watch::watch_comments))
        .route("/ui/watch/replies", get(crate::watch::watch_replies))
        .route("/ui/static/app.css", get(crate::assets::static_css))
        .route("/ui/static/htmx.min.js", get(crate::assets::static_htmx))
        .route("/ui/static/player.js", get(crate::assets::static_player))
        .route(
            "/ui/static/player-mini.js",
            get(crate::assets::static_player_mini),
        )
        .route(
            "/ui/static/player-history.js",
            get(crate::assets::static_player_history),
        )
        .route(
            "/ui/static/player-sb.js",
            get(crate::assets::static_player_sb),
        )
        .route("/ui/static/shaka.js", get(crate::assets::static_shaka))
        .route("/ui/static/ui.js", get(crate::assets::static_ui))
        .layer(from_fn(security_headers))
        .merge(crate::youtube_urls::routes())
        .with_state(state)
}

/// A 303 redirect to `target`.
pub fn redirect(target: &str) -> Response {
    (StatusCode::SEE_OTHER, [(header::LOCATION, target)]).into_response()
}

/// The body text of the no-database 404 page.
pub const NOT_ENABLED: &str = "Accounts are not enabled on this instance.";

/// The 404 page of an /ui route on an instance without an account
/// database, shared by every /ui page that needs the database: the layout
/// shell with the accounts-disabled notice, served as `text/html` with the
/// same security headers as the other /ui responses.
pub fn not_enabled_page() -> Response {
    (
        StatusCode::NOT_FOUND,
        Html(
            layout(
                "Subscriptions",
                None,
                "",
                html! {
                    h1 { "Subscriptions" }
                    p { (NOT_ENABLED) }
                },
            )
            .into_string(),
        ),
    )
        .into_response()
}

/// The page of a signed-in user in the layout shell.
fn signed_page(body: Markup, session: WebSession, title: &str) -> Response {
    let view = SessionView::from_session(&session);
    Html(layout(title, Some(&view), "", body).into_string()).into_response()
}

/// `GET /ui/`: the home page of a signed-in user, the 404 of an instance
/// without an account database, or a redirect to the sign-in page.
async fn home(session: Result<WebSession, WebSessionRejection>) -> Response {
    match session {
        Ok(session) => signed_page(
            html! {
                h1 { ("Welcome, ") (session.username) "!" }
                p { "Your feed will appear here." }
            },
            session,
            "rustpiped",
        ),
        Err(WebSessionRejection::NotEnabled) => not_enabled_page(),
        Err(WebSessionRejection::Unauthorized) => redirect("/ui/login"),
    }
}

/// `GET /ui/login`: the sign-in form. The `next` query value is kept only
/// when it passes [`sanitize_next`], and `error=invalid` shows the failed
/// login message. Signed-in users are redirected to the home page.
async fn login(
    session: Result<WebSession, WebSessionRejection>,
    query: Query<HashMap<String, String>>,
) -> Response {
    if session.is_ok() {
        return redirect("/ui/");
    }
    if matches!(session, Err(WebSessionRejection::NotEnabled)) {
        return not_enabled_page();
    }
    let next = query
        .get("next")
        .map(|value| sanitize_next(value))
        .filter(|next| *next != "/ui/");
    let next_field = match next {
        Some(next) => html! {
            input type="hidden" name="next" value=(next) ;
        },
        None => html! {},
    };
    let error_line = if query.get("error").is_some_and(|e| e == "invalid") {
        html! {
            p class="form-error" { "Wrong username or password." }
        }
    } else {
        html! {}
    };
    let body = html! {
        h1 { "Sign in" }
        form class="signin" method="post" action="/ui/login" hx-boost="false" {
            (next_field)
            label { "Username"
                input type="text" name="username" autocomplete="username" autofocus ;
            }
            label { "Password"
                input type="password" name="password" autocomplete="current-password" ;
            }
            button type="submit" { "Sign in" }
            (error_line)
        }
    };
    Html(layout("Sign in", None, "", body).into_string()).into_response()
}
