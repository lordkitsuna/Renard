//! The axum router of the server.

use axum::Router;
use axum::routing::get;

use proxy::ProxyConfig;
use proxy::ProxyState;

use crate::server_config::ServerConfig;

/// The axum router of the server: `/healthcheck` plus the proxy under
/// `/proxy`.
pub fn app(config: &ServerConfig, client: reqwest::Client) -> Router {
    let proxy_config = ProxyConfig {
        hash_secret: config.proxy.hash_secret.clone(),
        ..ProxyConfig::default()
    };
    Router::new()
        .route("/healthcheck", get(|| async { "OK" }))
        .nest(
            "/proxy",
            proxy::router(ProxyState {
                client,
                config: proxy_config,
            }),
        )
}
