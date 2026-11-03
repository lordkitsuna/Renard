//! The axum router of the server.

use api::ApiState;
use api::router as api_router;
use axum::Router;
use axum::routing::get;

use proxy::ProxyConfig;
use proxy::ProxyState;

use crate::server_config::ServerConfig;

/// The axum router of the server: `/healthcheck`, the public API and the
/// proxy under `/proxy`.
pub fn app(config: &ServerConfig, client: reqwest::Client) -> Router {
    let proxy_config = ProxyConfig {
        hash_secret: config.proxy.hash_secret.clone(),
        ..ProxyConfig::default()
    };
    Router::new()
        .route("/healthcheck", get(|| async { "OK" }))
        .merge(api_router(ApiState {
            public_url_proxy_base: config.public_url.proxy_base(),
        }))
        .nest(
            "/proxy",
            proxy::router(ProxyState {
                client,
                config: proxy_config,
            }),
        )
}
