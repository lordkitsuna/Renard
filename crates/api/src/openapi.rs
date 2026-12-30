//! `GET /x/openapi.json`: the OpenAPI description of the media-server
//! routes (`docs/openapi.json`), served from the binary so a client can
//! check its models against the instance it talks to.

use axum::http::header;
use axum::response::{IntoResponse, Response};

/// The OpenAPI document, as written in `docs/openapi.json`.
pub const OPENAPI_JSON: &str = include_str!("../../../docs/openapi.json");

/// Serves [`OPENAPI_JSON`].
pub(crate) async fn openapi_json() -> Response {
    ([(header::CONTENT_TYPE, "application/json")], OPENAPI_JSON).into_response()
}

#[cfg(test)]
#[path = "openapi_tests.rs"]
mod openapi_tests;
