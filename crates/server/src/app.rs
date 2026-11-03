//! The axum router of the server.

use std::sync::Arc;

use api::ApiState;
use api::router as api_router;
use axum::Router;
use axum::routing::get;

use extractor::Extractor;
use proxy::ProxyConfig;
use proxy::ProxyState;

use crate::server_config::ServerConfig;

/// The axum router of the server: `/healthcheck`, the public API and the
/// proxy under `/proxy`.
pub fn app<E>(config: &ServerConfig, client: reqwest::Client, extractor: E) -> Router
where
    E: Extractor + Send + Sync + 'static,
{
    let proxy_config = ProxyConfig {
        hash_secret: config.proxy.hash_secret.clone(),
        ..ProxyConfig::default()
    };
    Router::new()
        .route("/healthcheck", get(|| async { "OK" }))
        .merge(api_router(ApiState {
            extractor: Arc::new(extractor),
            public_url_proxy_base: config.public_url.proxy_base(),
            hash_secret: config.proxy.hash_secret.clone(),
        }))
        .nest(
            "/proxy",
            proxy::router(ProxyState {
                client,
                config: proxy_config,
            }),
        )
}
