//! The compatibility routes the upstream Piped backend exposes that the main
//! API does not: `/c/{name}` (channel by legacy user name),
//! `/registered/badge` (the shields.io registered-user badge) and
//! `/opensearch/suggestions` (the OpenSearch JSON format).
//!
//! The `/c/{name}` route reuses the existing `channel::user` handler as-is;
//! this module holds the two new handlers and the OPTIONS preflight answer
//! (upstream answers 200 with an empty body to every OPTIONS request,
//! ServerLauncher.java:63, and sends no CORS headers anywhere).

use axum::body::Body;
use axum::extract::Query;
use axum::extract::Request;
use axum::extract::State;
use axum::http::Method;
use axum::http::StatusCode;
use axum::http::header;
use axum::middleware::Next;
use axum::response::IntoResponse;
use axum::response::Json;
use axum::response::Response;
use serde::Deserialize;

use extractor::Extractor;

use crate::api_error::ApiError;
use crate::config::ApiState;

/// The query parameters of the OpenSearch suggestions route.
#[derive(Deserialize)]
pub struct OpensearchQuery {
    query: Option<String>,
}

/// The GET /registered/badge handler: a 302 to the shields.io badge carrying
/// the registered-user count (upstream: ServerLauncher.java:456-460,
/// GenericHandlers.java:15-21). Without a database it answers the 404
/// "accounts not enabled" like the account routes do.
pub async fn registered_badge<E>(State(state): State<ApiState<E>>) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    let Some(db) = state.db.clone() else {
        return ApiError::not_found(crate::accounts::NOT_ENABLED).into_response();
    };
    match db.user_count().await {
        Ok(count) => (
            StatusCode::FOUND,
            [
                (
                    header::LOCATION,
                    format!("https://img.shields.io/badge/Registered%20Users-{count}-blue"),
                ),
                (header::CACHE_CONTROL, "public, max-age=30".to_string()),
            ],
            "",
        )
            .into_response(),
        Err(_) => ApiError::unavailable("The database did not answer.").into_response(),
    }
}

/// The GET /opensearch/suggestions handler: the OpenSearch JSON format
/// `[query, [suggestions]]` (upstream: SearchHandlers.java:38-49), reusing
/// the cached extractor suggestions of `/suggestions`.
pub async fn opensearch_suggestions<E>(
    State(state): State<ApiState<E>>,
    Query(params): Query<OpensearchQuery>,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    let Some(query) = params.query.filter(|q| !q.is_empty()) else {
        return ApiError::invalid_request("query is a required parameter").into_response();
    };
    if query.len() > 100 {
        return ApiError::invalid_request("query is too long").into_response();
    }
    match state.extractor.suggestions(&query).await {
        Ok(suggestions) => (
            [(header::CACHE_CONTROL, "public, max-age=600")],
            Json(serde_json::json!([query, suggestions])),
        )
            .into_response(),
        Err(error) => ApiError::from(error).into_response(),
    }
}

/// The CORS preflight middleware: upstream answers every OPTIONS request
/// with 200 and an empty body (ServerLauncher.java:63) and sends no CORS
/// headers anywhere, so the middleware answers OPTIONS on API paths itself
/// and passes everything else through unchanged.
///
/// The proxy runs its own CORS preflight (with its own headers), so
/// `/proxy` and `/proxy/...` must not be answered here.
pub async fn preflight(request: Request, next: Next) -> Response {
    let path = request.uri().path();
    let is_proxy = path == "/proxy" || path.starts_with("/proxy/");
    if request.method() == Method::OPTIONS && !path.starts_with("/ui") && !is_proxy {
        Response::new(Body::empty())
    } else {
        next.run(request).await
    }
}
