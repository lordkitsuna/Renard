//! YouTube-style site URLs redirected to the web UI.
//!
//! A YouTube link with only the host swapped (what LibRedirect-style
//! extensions produce) must land on the matching web UI page. These routes
//! answer `303 See Other` to a fixed internal `/ui/...` path built only from
//! validated parts (never a user-supplied URL, so no open redirect); the
//! Piped JSON API is untouched.

use axum::Router;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse, Response};
use axum::routing::get;
use extractor::{ExtractError, Extractor};
use maud::html;
use std::collections::HashMap;

use api::ApiState;
use model::VideoId;

use crate::layout::layout;
use crate::playlist::valid_playlist_id;
use crate::search::truncate_q;

/// Upper bound (seconds) for the `t` start time, same limit as `/ui/watch`.
const MAX_T_SECS: u64 = 86_400;

/// Routes mirroring YouTube paths; each answers 303 to the matching `/ui`
/// page. Merge at the router root level next to the `/ui` routes.
pub fn routes<E>() -> Router<ApiState<E>>
where
    E: Extractor + Send + Sync + 'static,
{
    Router::new()
        .route("/", get(root_redirect))
        .route("/watch", get(watch_redirect))
        .route("/shorts/{id}", get(id_redirect))
        .route("/clip/{id}", get(clip_redirect))
        .route("/live/{id}", get(id_redirect))
        .route("/embed/{id}", get(id_redirect))
        .route("/v/{id}", get(id_redirect))
        .route("/playlist", get(playlist_redirect))
        .route("/results", get(results_redirect))
        .route("/{handle}", get(handle_redirect))
        .route("/{handle}/{tab}", get(handle_tab_redirect))
        // The HTML error pages are web-UI pages too: the same CSP and
        // frame denial as every `/ui` page.
        .layer(axum::middleware::from_fn(api::security_headers))
}

/// 303 to the given internal path, carrying the same security headers the
/// web UI pages carry.
fn redirect(location: &str) -> Response {
    (
        StatusCode::SEE_OTHER,
        [
            (axum::http::header::LOCATION, location.to_string()),
            (
                axum::http::header::REFERRER_POLICY,
                "same-origin".to_string(),
            ),
            (
                axum::http::header::X_CONTENT_TYPE_OPTIONS,
                "nosniff".to_string(),
            ),
            (axum::http::header::CACHE_CONTROL, "no-store".to_string()),
        ],
        "",
    )
        .into_response()
}

/// The shared web UI error page inside the layout shell, without internals.
fn error_page(status: StatusCode, title: &str, message: &str) -> Response {
    let body = html! {
        h1 { (title) }
        p { (message) }
        p { a href="/ui/" { "Go to the home page" } }
    };
    (
        status,
        Html(layout(title, None::<&crate::layout::SessionView>, "", body).into_string()),
    )
        .into_response()
}

/// `GET /` -> `/ui/` (only registered when no other `/` handler exists;
/// reported at the contract step 7).
async fn root_redirect() -> Response {
    redirect("/ui/")
}

/// `/watch?v=<id>[&t=<time>][&list=<pid>]` -> `/ui/watch?v=<id>[&t=<secs>][&list=<pid>]`.
/// `t` accepts `90`, `90s`, `1m30s`, `1h2m3s`; unparsable `t` is dropped.
async fn watch_redirect(Query(query): Query<HashMap<String, String>>) -> Response {
    let Some(id) = query.get("v").and_then(|v| VideoId::try_new(v).ok()) else {
        return error_page(
            StatusCode::NOT_FOUND,
            "Unknown video",
            "That video id is not valid.",
        )
        .into_response();
    };
    let mut location = format!("/ui/watch?v={id}");
    if let Some(secs) = query.get("t").and_then(|t| parse_time_spec(t)) {
        location.push_str(&format!("&t={secs}"));
    }
    if let Some(list) = query.get("list").filter(|list| valid_playlist_id(list)) {
        location.push_str(&format!("&list={list}"));
    }
    redirect(&location)
}

/// `/shorts/<id>`, `/live/<id>`, `/embed/<id>`, `/v/<id>` -> `/ui/watch?v=<id>`.
async fn id_redirect(Path(id): Path<String>) -> Response {
    match VideoId::try_new(&id) {
        Ok(_) => redirect(&format!("/ui/watch?v={id}")),
        Err(_) => error_page(
            StatusCode::NOT_FOUND,
            "Unknown video",
            "That video id is not valid.",
        )
        .into_response(),
    }
}

/// `/clip/<id>` -> `/ui/watch?v=<clipped video>`: the clip id is resolved
/// with the extractor (one upstream request, rate limited), like the
/// `/clips/{id}` API route.
async fn clip_redirect<E>(State(state): State<ApiState<E>>, Path(id): Path<String>) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    if !api::valid_clip_id(&id) {
        return error_page(
            StatusCode::NOT_FOUND,
            "Unknown clip",
            "That clip id is not valid.",
        );
    }
    match state.extractor.resolve_clip(&id).await {
        Ok(video) => redirect(&format!("/ui/watch?v={video}")),
        Err(ExtractError::NotFound) => error_page(
            StatusCode::NOT_FOUND,
            "Unknown clip",
            "That clip does not exist.",
        ),
        Err(_) => error_page(
            StatusCode::BAD_GATEWAY,
            "Upstream error",
            "The clip could not be looked up. Please try again in a minute.",
        ),
    }
}

/// `/playlist?list=<id>` -> `/ui/playlist/<id>`.
async fn playlist_redirect(Query(query): Query<HashMap<String, String>>) -> Response {
    match query.get("list").filter(|list| valid_playlist_id(list)) {
        Some(list) => redirect(&format!("/ui/playlist/{list}")),
        None => error_page(
            StatusCode::BAD_REQUEST,
            "Unknown playlist",
            "That playlist id is not valid.",
        )
        .into_response(),
    }
}

/// `/results?search_query=<q>` -> `/ui/search?q=<q>` (same truncation rule as
/// `/ui/search`, percent-encoded with the existing helper).
async fn results_redirect(Query(query): Query<HashMap<String, String>>) -> Response {
    match query.get("search_query").cloned() {
        Some(q) => redirect(&format!(
            "/ui/search?q={}",
            crate::urlenc::url_encode(&truncate_q(&q))
        )),
        None => error_page(
            StatusCode::BAD_REQUEST,
            "Missing search query",
            "No search query given.",
        )
        .into_response(),
    }
}

/// `/@<handle>` -> channel page; the handle is resolved with the extractor's
/// `channel_by_name` (cached and rate-limited like every other upstream
/// call), upstream not found -> HTML 404, upstream failure -> 502 page.
async fn handle_redirect<E>(
    State(state): State<ApiState<E>>,
    Path(handle): Path<String>,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    channel_page_for_handle(&state, &handle).await
}

/// `/@<handle>/<tab>` -> channel page; the tab is accepted and ignored for
/// now.
async fn handle_tab_redirect<E>(
    State(state): State<ApiState<E>>,
    Path((handle, _tab)): Path<(String, String)>,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    channel_page_for_handle(&state, &handle).await
}

async fn channel_page_for_handle<E>(state: &ApiState<E>, handle: &str) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    // The extractor resolves a name with its `@` as a handle (`/@name`)
    // and one without as a legacy user name (`/user/name`).
    if !handle.starts_with('@') {
        return error_page(
            StatusCode::NOT_FOUND,
            "Page not found",
            "There is no page at this address. Check the link, or search for what you were looking for.",
        )
        .into_response();
    }
    match state.extractor.channel_by_name(handle).await {
        Ok(channel) => match channel.id {
            Some(id) => redirect(&format!("/ui/channel/{id}")),
            None => error_page(
                StatusCode::BAD_GATEWAY,
                "Upstream error",
                "The channel has no id. Please try again in a minute.",
            )
            .into_response(),
        },
        Err(ExtractError::NotFound) => error_page(
            StatusCode::NOT_FOUND,
            "Unknown channel",
            "That channel does not exist.",
        )
        .into_response(),
        Err(_) => error_page(
            StatusCode::BAD_GATEWAY,
            "Upstream error",
            "The extractor could not answer. Please try again in a minute.",
        )
        .into_response(),
    }
}

/// Parse a YouTube start-time spec (`90`, `90s`, `1m30s`, `1h2m3s`) into
/// seconds, capped at `MAX_T_SECS`. Returns `None` when unparsable.
pub(crate) fn parse_time_spec(spec: &str) -> Option<u64> {
    let spec = spec.trim();
    if spec.is_empty() {
        return None;
    }
    let mut total: u64 = 0;
    let mut rest = spec;
    let mut saw_unit = false;
    for (unit, unit_secs) in [("h", 3600u64), ("m", 60u64), ("s", 1u64)] {
        let Some(idx) = rest.find(unit) else {
            continue;
        };
        let digits = &rest[..idx];
        if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        total = total.checked_add(digits.parse::<u64>().ok()?.saturating_mul(unit_secs))?;
        rest = &rest[idx + 1..];
        saw_unit = true;
    }
    if !saw_unit && !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()) {
        total = total.saturating_add(rest.parse::<u64>().ok()?);
        rest = "";
    }
    if rest.is_empty() {
        Some(total.min(MAX_T_SECS))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_time_spec_formats() {
        assert_eq!(parse_time_spec("90"), Some(90));
        assert_eq!(parse_time_spec("90s"), Some(90));
        assert_eq!(parse_time_spec("1m30s"), Some(90));
        assert_eq!(parse_time_spec("1h2m3s"), Some(3723));
        assert_eq!(parse_time_spec("2h"), Some(7200));
    }

    #[test]
    fn parse_time_spec_caps_at_limit() {
        assert_eq!(parse_time_spec("86400"), Some(86400));
        assert_eq!(parse_time_spec("90000"), Some(86400));
        assert_eq!(parse_time_spec("25h"), Some(86400));
    }

    #[test]
    fn parse_time_spec_junk_is_dropped() {
        assert_eq!(parse_time_spec(""), None);
        assert_eq!(parse_time_spec("junk"), None);
        assert_eq!(parse_time_spec("1x"), None);
        assert_eq!(parse_time_spec("-5"), None);
        assert_eq!(parse_time_spec("1m1h"), None);
        assert_eq!(parse_time_spec("1m"), Some(60));
    }
}
