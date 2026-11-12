//! The embedded stylesheet and its static-asset handler.

use std::collections::HashMap;
use std::sync::OnceLock;

use axum::extract::Query;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};

/// The embedded stylesheet, served at `/ui/static/app.css`.
pub const CSS: &str = include_str!("../assets/app.css");

/// The stylesheet version hash for the `?v=` query parameter: the first 16
/// hex characters of the sha256 of [`CSS`], computed once at startup with
/// [`auth::hash_token`], the same sha256 helper the account system uses.
pub fn css_hash() -> &'static str {
    static HASH: OnceLock<String> = OnceLock::new();
    HASH.get_or_init(|| {
        let digest = auth::hash_token(CSS);
        let mut hex = String::with_capacity(16);
        for byte in digest.iter().take(8) {
            hex.push_str(&format!("{byte:02x}"));
        }
        hex
    })
}

/// `GET /ui/static/app.css`: the embedded stylesheet; `Cache-Control` is
/// immutable only when the `?v=` parameter matches [`css_hash`].
pub async fn static_css(query: Query<HashMap<String, String>>) -> Response {
    let cache = if query.get("v").is_some_and(|v| v == css_hash()) {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "text/css; charset=utf-8"),
            (header::CACHE_CONTROL, cache),
        ],
        CSS,
    )
        .into_response()
}
