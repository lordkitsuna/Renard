//! The `GET /meta` route and its response types.

use axum::response::Json;
use serde::Serialize;

/// The `api` section of /meta.
#[derive(Serialize)]
pub(crate) struct MetaApi {
    #[serde(rename = "libretube-sync")]
    libretube_sync: String,
}

/// The `capabilities` section of /meta.
#[derive(Serialize)]
pub(crate) struct MetaCapabilities {
    oidc: bool,
}

/// The GET /meta response.
#[derive(Serialize)]
pub(crate) struct MetaResponse {
    api: MetaApi,
    version: String,
    capabilities: MetaCapabilities,
}

/// Instance metadata for the sync client: no auth, works without a database.
pub(crate) async fn ltsync_meta() -> Json<MetaResponse> {
    Json(MetaResponse {
        api: MetaApi {
            libretube_sync: "1.0.0".to_string(),
        },
        version: env!("CARGO_PKG_VERSION").to_string(),
        capabilities: MetaCapabilities { oidc: false },
    })
}
