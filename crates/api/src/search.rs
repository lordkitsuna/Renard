//! The GET /search, GET /nextpage/search and GET /suggestions endpoints.

use axum::extract::Query;
use axum::extract::State;
use axum::response::Json;
use extractor::ExtractError;
use extractor::Extractor;
use model::music_search::MusicSearchKind;
use model::search::SearchFilter;
use model::search::SearchResult;
use serde::Deserialize;
use std::str::FromStr;

use crate::api_error::ApiError;
use crate::config::ApiState;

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
    let result = match MusicSearchKind::from_filter(&filter) {
        Some(kind) => state.extractor.music_search(&query, kind).await?,
        None => {
            // An unknown filter degrades to `all` instead of failing: Piped
            // clients offer filter values we do not model.
            let filter = SearchFilter::from_str(&filter).unwrap_or(SearchFilter::All);
            state.extractor.search(&query, filter).await?
        }
    };
    Ok(Json(crate::proxy_images::proxy_result(
        result,
        &state.public_url_proxy_base,
        state.hash_secret.as_deref(),
    )))
}

/// The GET /nextpage/search handler: fetches the next search page encoded in
/// `nextpage`, with every item's image proxied. The token may continue an
/// ordinary or a music search; the extractor decides which.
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
    let result = match state.extractor.search_next(nextpage).await {
        Err(ExtractError::BadNextPage) => state.extractor.music_search_next(nextpage).await?,
        other => other?,
    };
    Ok(Json(crate::proxy_images::proxy_result(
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
