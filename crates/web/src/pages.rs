//! The routes of the web UI: the router of every `/ui` page, form post and
//! static asset, and the pages that live here (home, sign-in, Twitch).

use std::collections::HashMap;

use axum::Router;
use axum::extract::{DefaultBodyLimit, Path, Query, Request, State};
use axum::http::{StatusCode, header};
use axum::middleware::{Next, from_fn};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use extractor::Extractor;
use maud::{Markup, html};

use api::{
    ApiState, ResolvedWebSession, SourceError, WebSession, WebSessionRejection, sanitize_next,
    security_headers,
};

use crate::layout::{SessionView, layout};
use crate::twitch_public::PublicChannel;

/// The router of the web UI: every `/ui` page, form post and static asset,
/// with the same security headers as the session routes, plus the
/// YouTube-style redirects (which set their own headers).
pub fn router<E>(state: ApiState<E>) -> Router
where
    E: Extractor + Send + Sync + 'static,
{
    Router::new()
        .route("/ui/", get(home))
        .route("/ui/login", get(login))
        .route("/ui/search", get(crate::search::search_page))
        .route("/ui/search/more", get(crate::search::search_more))
        .route("/ui/search/twitch", get(crate::search::search_twitch_row))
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
        .route(
            "/ui/history",
            get(crate::history_page::history_page).post(crate::history::history_post),
        )
        .route("/ui/history/remove", post(crate::history_page::remove_post))
        .route("/ui/history/clear", post(crate::history_page::clear_post))
        .route("/ui/history/pause", post(crate::history_page::pause_post))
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
            "/ui/settings/youtube-cookies",
            post(crate::youtube_cookies::store_post),
        )
        .route(
            "/ui/settings/youtube-cookies/test",
            post(crate::youtube_cookies::test_post),
        )
        .route(
            "/ui/settings/youtube-cookies/remove",
            post(crate::youtube_cookies::remove_post),
        )
        .route(
            "/ui/settings/feed-token",
            post(crate::feed_link::create_post),
        )
        .route(
            "/ui/settings/feed-token/remove",
            post(crate::feed_link::remove_post),
        )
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
            "/ui/playlists",
            get(crate::user_playlists::playlists_page).post(crate::user_playlists::create_post),
        )
        .route("/ui/playlists/add", post(crate::user_playlists::add_post))
        .route(
            "/ui/playlist/{id}/edit",
            post(crate::user_playlists::edit_post),
        )
        .route(
            "/ui/playlist/{id}/delete",
            post(crate::user_playlists::delete_post),
        )
        .route(
            "/ui/playlist/{id}/remove",
            post(crate::user_playlists::remove_post),
        )
        .route(
            "/ui/playlist/{id}/more",
            get(crate::playlist::playlist_more),
        )
        .route(
            "/ui/playlist/{id}/prefs",
            post(crate::playlist_prefs::playlist_prefs_post),
        )
        .route("/ui/watch", get(crate::watch::watch_page))
        .route("/ui/prefetch", get(crate::prefetch::prefetch))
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
        .route("/ui/static/twitch.js", get(crate::assets::static_twitch))
        .route("/ui/static/chat.js", get(crate::assets::static_chat))
        .route(
            "/ui/static/player-extras.js",
            get(crate::assets::static_player_extras),
        )
        .route("/ui/transcript", get(crate::transcript::transcript_page))
        .route("/ui/admin", get(crate::admin::admin_page))
        .route(
            "/ui/subscriptions/groups",
            get(crate::sub_groups::groups_page).post(crate::sub_groups::create_post),
        )
        .route(
            "/ui/subscriptions/groups/{id}",
            get(crate::sub_groups::group_page_get),
        )
        .route(
            "/ui/subscriptions/groups/{id}/rename",
            post(crate::sub_groups::rename_post),
        )
        .route(
            "/ui/subscriptions/groups/{id}/channels",
            post(crate::sub_groups::channels_post),
        )
        .route(
            "/ui/subscriptions/groups/{id}/delete",
            post(crate::sub_groups::delete_post),
        )
        .route("/ui/tw/{login}", get(twitch_page))
        .route("/ui/tw/{login}/chat", post(crate::twitch_link::send_post))
        .route(
            "/ui/settings/twitch/link",
            post(crate::twitch_link::link_post),
        )
        .route(
            "/ui/settings/twitch/check",
            post(crate::twitch_link::check_post),
        )
        .route(
            "/ui/settings/twitch/unlink",
            post(crate::twitch_link::unlink_post),
        )
        .route(
            "/ui/settings/twitch-session",
            post(crate::twitch_adfree::store_post),
        )
        .route(
            "/ui/settings/twitch-session/remove",
            post(crate::twitch_adfree::remove_post),
        )
        .route(
            "/ui/settings/preferences",
            post(crate::preferences::save_post),
        )
        .route("/ui/prefs", post(crate::preferences::player_post))
        .route("/ui/tw/v/{id}", get(twitch_vod_page))
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            api::web_images::with_image_proxy::<E>,
        ))
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            resolve_session::<E>,
        ))
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            api::rescope_session_cookie::<E>,
        ))
        .layer(from_fn(security_headers))
        .merge(crate::youtube_urls::routes())
        .with_state(state)
}

/// Looks the request's web session up once, before the page (decisions-d):
/// the page's [`WebSession`] extractor reuses the answer, and a database
/// that does not answer gets the 503 page here, so no page renders as
/// signed out (or with default preferences) because of it. The static
/// assets need no session.
async fn resolve_session<E>(
    State(state): State<ApiState<E>>,
    mut request: Request,
    next: Next,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    if request.uri().path().starts_with("/ui/static/") {
        return next.run(request).await;
    }
    let resolved = WebSession::resolve(&state, request.headers()).await;
    if matches!(resolved, Err(WebSessionRejection::Unavailable)) {
        return unavailable_page();
    }
    request
        .extensions_mut()
        .insert(ResolvedWebSession(resolved));
    next.run(request).await
}

/// `GET /ui/tw/{login}`: the minimal Twitch watch page. Logins that cannot
/// be routed (not `[A-Za-z0-9_]{1,30}`) get a not-found page; a login the
/// user's live-status table does not list is asked from Twitch (ux-2), and
/// a channel that is not live gets a short "not live" page. Only the
/// login is echoed back, escaped by the markup builder. Below the player
/// or the notice both variants show the channel's past broadcasts; a list
/// that cannot be loaded leaves the page without the section.
async fn twitch_page<E>(
    state: State<ApiState<E>>,
    session: Result<WebSession, WebSessionRejection>,
    Path(login): Path<String>,
    Query(query): Query<std::collections::HashMap<String, String>>,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    let signed_in = session.as_ref().ok();
    let view = signed_in.map(SessionView::from_session);
    if !is_twitch_login(&login) {
        return html_page(
            StatusCode::NOT_FOUND,
            crate::twitch::render_not_found(view.as_ref()),
        );
    }
    let live = live_twitch_channel(&state, signed_in, &login).await;
    let vods = past_broadcasts(&state, &login, query.get("cursor").map(String::as_str)).await;
    // Emote images are proxied client-side from this base; the proxy
    // serves exactly that emote URL shape unsigned (owner 12-19).
    let emote_base = Some(state.public_url_proxy_base.as_str());
    let send = match signed_in {
        Some(session) => crate::twitch_link::page_send_box(&state, session, &login).await,
        None => None,
    };
    // Followed channels come from the live table; any other channel is
    // asked from Twitch (ux-2), so every live channel plays.
    let live = match live {
        Some(live) => Some(live),
        None => match crate::twitch_public::public_channel(&state, &login).await {
            PublicChannel::Live(live) => Some(live),
            PublicChannel::Offline | PublicChannel::Unanswered => None,
        },
    };
    let page = match live {
        Some(live) => crate::twitch::render_with_send(
            &live,
            vods.as_ref(),
            view.as_ref(),
            emote_base,
            send.as_ref(),
        ),
        None => crate::twitch::render_offline_with_send(
            &login,
            vods.as_ref(),
            view.as_ref(),
            emote_base,
            send.as_ref(),
        ),
    };
    html_page(StatusCode::OK, page)
}

/// `GET /ui/tw/v/{id}`: the Twitch VOD page. The metadata comes from the
/// same metadata-only call as `/x/streams/twitch/vod/{id}` (no playback
/// token: that is fetched when the player island loads the rewritten
/// master playlist); the page itself links only to our own endpoints.
/// Unknown or deleted VODs get a friendly 404
/// page, and a throttling upstream a friendly retry page.
async fn twitch_vod_page<E>(
    state: State<ApiState<E>>,
    session: Result<WebSession, WebSessionRejection>,
    Path(id): Path<String>,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    let view = session.as_ref().ok().map(SessionView::from_session);
    if !is_twitch_vod_id(&id) {
        return html_page(
            StatusCode::NOT_FOUND,
            crate::twitch::render_vod_not_found(view.as_ref()),
        );
    }
    let page = match state.twitch.vod_details(&id).await {
        Ok(playback) => {
            let vod = crate::twitch::TwitchVodView {
                id: id.clone(),
                title: playback
                    .title
                    .clone()
                    .unwrap_or_else(|| "Twitch video".to_string()),
                channel_login: playback.channel_login.clone(),
                created_ms: playback.created_at_ms,
                expires_ms: playback.expires_at_ms,
                length_seconds: playback.length_seconds,
                muted: !playback.muted_segments.is_empty(),
            };
            (
                StatusCode::OK,
                crate::twitch::render_vod(&vod, view.as_ref()),
            )
        }
        Err(SourceError::NotFound) => (
            StatusCode::NOT_FOUND,
            crate::twitch::render_vod_not_found(view.as_ref()),
        ),
        // Throttling and every other upstream failure read the same to
        // the visitor: a friendly page that asks to retry.
        Err(_) => (
            StatusCode::SERVICE_UNAVAILABLE,
            crate::twitch::render_vod_unavailable(view.as_ref()),
        ),
    };
    html_page(page.0, page.1)
}

/// A Twitch VOD id: a non-empty run of at most 20 digits (the grammar the
/// `/x` routes accept).
fn is_twitch_vod_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 20 && id.bytes().all(|byte| byte.is_ascii_digit())
}

/// One page of the channel's past broadcasts for the page footer. Any
/// upstream failure (or a malformed cursor) leaves the page without the
/// section; the thumbnails are routed through the image proxy.
async fn past_broadcasts<E>(
    state: &ApiState<E>,
    login: &str,
    cursor: Option<&str>,
) -> Option<crate::twitch::TwitchVodsView>
where
    E: Extractor + Send + Sync + 'static,
{
    let page = state.twitch.list_vods(login, cursor).await.ok()?;
    let rows = page
        .items
        .iter()
        .map(|item| crate::twitch::TwitchVodRow {
            id: item.id.clone(),
            title: item
                .title
                .clone()
                .unwrap_or_else(|| "Untitled broadcast".to_string()),
            created_ms: item.created_at_ms,
            length_seconds: item.length_seconds,
            views: item.view_count,
            thumbnail: item.thumbnail.clone().map(|thumbnail| {
                // Twitch's template is `{width}x{height}`; Twitch CDN
                // images need the proxy's Twitch route.
                let expanded = thumbnail
                    .replace("{width}x{height}", "480x270")
                    .replace("{w}x{h}", "480x270");
                api::proxy_images::proxy_any_image(
                    Some(expanded),
                    &state.public_url_proxy_base,
                    state.hash_secret.as_deref(),
                )
                .unwrap_or_else(|| thumbnail.clone())
            }),
        })
        .collect();
    Some(crate::twitch::TwitchVodsView {
        rows,
        next_cursor: page.next_cursor,
    })
}

/// The login grammar Twitch itself documents: 1-30 letters, numbers and
/// underscores. Anything else is not routable here.
fn is_twitch_login(login: &str) -> bool {
    (1..=30).contains(&login.len())
        && login
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// Looks the login up in the poller's live table, for signed-in users
/// only (the table is keyed by follow). A missing session, a missing
/// channel or a database failure all read as "not live": the page
/// degrades to text, never to a broken player slot.
async fn live_twitch_channel<E>(
    state: &ApiState<E>,
    session: Option<&WebSession>,
    login: &str,
) -> Option<crate::twitch::TwitchLiveView>
where
    E: Extractor + Send + Sync + 'static,
{
    let session = session?;
    let db = state.db.as_ref()?;
    let user = &session.user;
    let rows = api::twitch_live_for_user(db.pool(), user.id).await.ok()?;
    rows.iter()
        .find(|row| row.login.eq_ignore_ascii_case(login))
        .map(|row| crate::twitch::TwitchLiveView {
            login: row.login.clone(),
            name: row.name.clone(),
            title: row.title.clone(),
            viewers: row.viewers,
            started_ms: row.started_ms,
        })
}

/// A page served with `text/html` and the route's security headers.
fn html_page(status: StatusCode, page: String) -> Response {
    (status, Html(page)).into_response()
}

/// A 303 redirect to `target`.
pub fn redirect(target: &str) -> Response {
    (StatusCode::SEE_OTHER, [(header::LOCATION, target)]).into_response()
}

/// The body text of the no-database 404 page (also behind "Sign in" there).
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
                "No accounts",
                None,
                "",
                html! {
                    h1 { "No accounts here" }
                    p { (NOT_ENABLED) }
                    p class="muted" {
                        "Search, watching and Twitch pages work without signing in: "
                        "use the search box above to get started."
                    }
                },
            )
            .into_string(),
        ),
    )
        .into_response()
}

/// The body text of the 503 page.
pub const UNAVAILABLE: &str = "Accounts are temporarily unavailable. Please try again in a minute.";

/// The 503 page of an /ui route whose account database did not answer
/// (decisions-d): the session may be valid, so it is not treated as
/// signed out. The layout shell without a session, like the 404 page.
pub fn unavailable_page() -> Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        Html(
            layout(
                "Temporarily unavailable",
                None,
                "",
                html! {
                    h1 { "Temporarily unavailable" }
                    p { (UNAVAILABLE) }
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
            crate::brand::NAME,
        ),
        Err(WebSessionRejection::Unavailable) => unavailable_page(),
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
