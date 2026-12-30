//! The GET /channel/{id}, GET /user/{name}, GET /@/{handle},
//! GET /nextpage/channel/{id} and GET /channels/tabs endpoints.

use axum::extract::Path;
use axum::extract::Query;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::http::HeaderValue;
use axum::http::StatusCode;
use axum::http::header;
use axum::response::IntoResponse;
use axum::response::Json;
use axum::response::Response;
use extractor::ExtractError;
use extractor::Extractor;
use model::channel::{Channel, ChannelTabPage, StreamsPage};
use serde::Deserialize;

use crate::api_error::ApiError;
use crate::config::ApiState;

/// The query parameters of GET /nextpage/channel/{id}; `None` when the
/// parameter is missing.
#[derive(Deserialize)]
pub struct ChannelNextParams {
    pub nextpage: Option<String>,
}

/// The query parameters of GET /channels/tabs; `None` when a parameter is
/// missing.
#[derive(Deserialize)]
pub struct ChannelTabParams {
    pub data: Option<String>,
    pub nextpage: Option<String>,
}

/// Checks that `id` looks like a YouTube channel ID: "UC" followed by 22
/// alphanumeric or `-`/`_` characters, for 24 characters total.
pub fn valid_channel_id(id: &str) -> bool {
    id.len() == 24
        && id.starts_with("UC")
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

/// The 400 returned for a channel ID that does not look like "UC" plus 22
/// ID characters.
fn invalid_channel_id() -> ApiError {
    ApiError::invalid_request("invalid channel id")
}

/// True when the client asks for an HTML page rather than the JSON API: the
/// `Accept` header contains `text/html` and contains no `application/json`.
/// Browser navigations send `Accept: text/html, ...`; JSON clients send
/// `application/json` (or nothing).
pub fn wants_html(headers: &HeaderMap) -> bool {
    let mut wants_html = false;
    let mut wants_json = false;
    for value in headers.get_all(header::ACCEPT) {
        let Ok(value) = value.to_str() else {
            continue;
        };
        if value.contains("text/html") {
            wants_html = true;
        }
        if value.contains("application/json") {
            wants_json = true;
        }
    }
    wants_html && !wants_json
}

/// A 303 to an internal `/ui/...` path carrying the same security headers the
/// web UI carries; never a user-supplied URL.
fn html_redirect(location: &str) -> Response {
    (
        StatusCode::SEE_OTHER,
        [
            (header::LOCATION, location),
            (header::REFERRER_POLICY, "same-origin"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        "",
    )
        .into_response()
}

/// The HTML branch of a name-based channel route: resolve the name with the
/// extractor (one cached, rate-limited upstream call, the same cost as the
/// JSON path) and 303 to the channel page.
async fn channel_redirect_for_name<E>(state: &ApiState<E>, name: &str) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    match state.extractor.channel_by_name(name).await {
        Ok(channel) => match channel.id {
            Some(id) => html_redirect(&format!("/ui/channel/{id}")),
            None => (
                StatusCode::BAD_GATEWAY,
                "The channel has no id. Please try again in a minute.",
            )
                .into_response(),
        },
        Err(ExtractError::NotFound) => {
            (StatusCode::NOT_FOUND, "Channel not found.").into_response()
        }
        Err(_) => (
            StatusCode::BAD_GATEWAY,
            "The extractor could not answer. Please try again in a minute.",
        )
            .into_response(),
    }
}

/// The GET /channel/{id} handler: fetches the channel and returns it with its
/// avatar, banner and every related stream proxied. Browsers (Accept with
/// `text/html` and no `application/json`) get a 303 to the web UI page.
pub async fn channel<E>(
    headers: HeaderMap,
    State(state): State<ApiState<E>>,
    Path(id): Path<String>,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    // Checked before the redirect too: the decoded id lands in `Location`.
    if !valid_channel_id(&id) {
        return invalid_channel_id().into_response();
    }
    if wants_html(&headers) {
        return html_redirect(&format!("/ui/channel/{id}"));
    }
    match state.extractor.channel(&id).await {
        Ok(channel) => Json(crate::proxy_images::proxy_channel(
            channel,
            &state.public_url_proxy_base,
            state.hash_secret.as_deref(),
        ))
        .into_response(),
        Err(error) => ApiError::from(error).into_response(),
    }
}

/// The GET /user/{name} handler: fetches the channel by its legacy user name.
/// Browsers get a 303 to the resolved channel page.
pub async fn user<E>(
    headers: HeaderMap,
    State(state): State<ApiState<E>>,
    Path(name): Path<String>,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    if wants_html(&headers) {
        return channel_redirect_for_name(&state, &name).await;
    }
    match state.extractor.channel_by_name(&name).await {
        Ok(channel) => {
            let mut response = Json(crate::proxy_images::proxy_channel(
                channel,
                &state.public_url_proxy_base,
                state.hash_secret.as_deref(),
            ))
            .into_response();
            response.headers_mut().insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static("public, max-age=600"),
            );
            response
        }
        Err(error) => ApiError::from(error).into_response(),
    }
}

/// The GET /@/{handle} handler: fetches the channel by its `@handle`.
pub async fn user_handle<E>(
    State(state): State<ApiState<E>>,
    Path(handle): Path<String>,
) -> Result<Json<Channel>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let channel = state
        .extractor
        .channel_by_name(&format!("@{handle}"))
        .await?;
    Ok(Json(crate::proxy_images::proxy_channel(
        channel,
        &state.public_url_proxy_base,
        state.hash_secret.as_deref(),
    )))
}

/// The GET /nextpage/channel/{id} handler: fetches the next Videos page of
/// the channel, with every stream proxied.
pub async fn channel_next<E>(
    State(state): State<ApiState<E>>,
    Path(id): Path<String>,
    Query(params): Query<ChannelNextParams>,
) -> Result<Json<StreamsPage>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    if !valid_channel_id(&id) {
        return Err(invalid_channel_id());
    }
    let nextpage = params
        .nextpage
        .filter(|nextpage| !nextpage.is_empty())
        .ok_or_else(|| ApiError::invalid_request("nextpage is a required parameter"))?;
    let page = state.extractor.channel_next(&id, &nextpage).await?;
    Ok(Json(crate::proxy_images::proxy_streams_page(
        page,
        &state.public_url_proxy_base,
        state.hash_secret.as_deref(),
    )))
}

/// The GET /channels/tabs handler: fetches a page of the channel tab encoded
/// in `data`, with every item proxied.
pub async fn channel_tab<E>(
    State(state): State<ApiState<E>>,
    Query(params): Query<ChannelTabParams>,
) -> Result<Json<ChannelTabPage>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let data = params
        .data
        .filter(|data| !data.is_empty())
        .ok_or_else(|| ApiError::invalid_request("data is a required parameter"))?;
    let nextpage = params.nextpage.filter(|nextpage| !nextpage.is_empty());
    let page = state
        .extractor
        .channel_tab(&data, nextpage.as_deref())
        .await?;
    Ok(Json(crate::proxy_images::proxy_tab_page(
        page,
        &state.public_url_proxy_base,
        state.hash_secret.as_deref(),
    )))
}

#[cfg(test)]
mod tests {
    use axum::http::HeaderMap;
    use axum::http::HeaderValue;
    use axum::http::header;

    use super::wants_html;

    fn headers_with_accept(accept: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(
            header::ACCEPT,
            HeaderValue::from_str(accept).expect("a valid accept value"),
        );
        headers
    }

    #[test]
    fn wants_html_for_browser_accept() {
        assert!(wants_html(&headers_with_accept(
            "text/html,application/xhtml+xml"
        )));
    }

    #[test]
    fn wants_no_html_for_json_accept() {
        assert!(!wants_html(&headers_with_accept("application/json")));
    }

    #[test]
    fn wants_no_html_when_json_also_accepted() {
        let mut headers = headers_with_accept("text/html, application/json;q=0.9");
        headers.append(header::ACCEPT, HeaderValue::from_static("application/json"));
        assert!(!wants_html(&headers));
    }

    #[test]
    fn wants_no_html_for_wildcard_accept() {
        assert!(!wants_html(&headers_with_accept("*/*")));
    }

    #[test]
    fn wants_no_html_without_accept() {
        assert!(!wants_html(&HeaderMap::new()));
    }
}
