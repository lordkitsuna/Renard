//! The GET /search, GET /nextpage/search and GET /suggestions endpoints.

use axum::extract::Query;
use axum::extract::State;
use axum::response::Json;
use extractor::Extractor;
use model::search::SearchFilter;
use model::search::SearchResult;
use serde::Deserialize;
use std::str::FromStr;

use crate::api_error::ApiError;
use crate::config::ApiState;
use crate::stream_urls::proxy_content_item;

/// The query parameters of GET /search; `None` when the parameter is missing.
#[derive(Deserialize)]
pub struct SearchParams {
    pub q: Option<String>,
    pub filter: Option<String>,
}

/// The query parameters of GET /nextpage/search; `None` when the parameter is
/// missing.
#[derive(Deserialize)]
pub struct NextSearchParams {
    pub q: Option<String>,
    pub nextpage: Option<String>,
}

/// The query parameters of GET /suggestions; `None` when the parameter is
/// missing.
#[derive(Deserialize)]
pub struct SuggestionParams {
    pub query: Option<String>,
}

/// The GET /search handler: searches YouTube for `q`, restricted to the item
/// types in `filter`, with every item's image proxied.
pub async fn search<E>(
    State(state): State<ApiState<E>>,
    Query(params): Query<SearchParams>,
) -> Result<Json<SearchResult>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let query = params
        .q
        .filter(|q| !q.is_empty())
        .ok_or_else(|| ApiError::invalid_request("query and filter are required parameters"))?;
    let filter = params
        .filter
        .filter(|filter| !filter.is_empty())
        .ok_or_else(|| ApiError::invalid_request("query and filter are required parameters"))?;
    let filter =
        SearchFilter::from_str(&filter).map_err(|_| ApiError::invalid_request("invalid filter"))?;
    let result = state.extractor.search(&query, filter).await?;
    Ok(Json(proxy_result(
        result,
        &state.public_url_proxy_base,
        state.hash_secret.as_deref(),
    )))
}

/// The GET /nextpage/search handler: fetches the next search page encoded in
/// `nextpage`, with every item's image proxied.
pub async fn search_next<E>(
    State(state): State<ApiState<E>>,
    Query(params): Query<NextSearchParams>,
) -> Result<Json<SearchResult>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let query = params.q.as_deref().unwrap_or_default();
    let nextpage = params.nextpage.as_deref().unwrap_or_default();
    if query.is_empty() || nextpage.is_empty() {
        return Err(ApiError::invalid_request(
            "query and nextpage are required parameter",
        ));
    }
    let result = state.extractor.search_next(nextpage).await?;
    Ok(Json(proxy_result(
        result,
        &state.public_url_proxy_base,
        state.hash_secret.as_deref(),
    )))
}

/// The GET /suggestions handler: returns YouTube search suggestions for the
/// partial `query`.
pub async fn suggestions<E>(
    State(state): State<ApiState<E>>,
    Query(params): Query<SuggestionParams>,
) -> Result<Json<Vec<String>>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let query = params
        .query
        .filter(|query| !query.is_empty())
        .ok_or_else(|| ApiError::invalid_request("query is a required parameter"))?;
    if query.chars().count() > 100 {
        return Err(ApiError::invalid_request("query is too long"));
    }
    let suggestions = state.extractor.suggestions(&query).await?;
    Ok(Json(suggestions))
}

/// Returns a copy of `result` with every item's image proxied.
fn proxy_result(result: SearchResult, proxy_base: &str, hash_secret: Option<&str>) -> SearchResult {
    let mut result = result;
    result.items = result
        .items
        .into_iter()
        .map(|item| proxy_content_item(item, proxy_base, hash_secret))
        .collect();
    result
}
