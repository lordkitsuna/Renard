//! The GET /trending handler.
//!
//! YouTube removed the trending feed on 2025-07-21 (see PLAN.md Decisions),
//! so the route stays for legacy clients and always answers an empty list.

use axum::response::Json;
use serde_json::json;

/// The GET /trending handler.
///
/// The optional `region` query parameter is ignored.
pub async fn trending() -> Json<serde_json::Value> {
    Json(json!([]))
}
