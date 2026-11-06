//! The axum router of the server.

use std::sync::Arc;

use api::ApiState;
use api::router as api_router;
use axum::Router;
use axum::routing::get;

use extractor::Extractor;
use proxy::ProxyConfig;
use proxy::ProxyState;
use relay::DeArrowClient;
use relay::RelayConfig;
use relay::SponsorBlockClient;

use crate::server_config::ServerConfig;

/// The axum router of the server: `/healthcheck`, the public API and the
/// proxy under `/proxy`.
pub fn app<E>(
    config: &ServerConfig,
    client: reqwest::Client,
    extractor: E,
    relay_config: RelayConfig,
) -> Router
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
            sponsorblock: Arc::new(SponsorBlockClient::new(relay_config.clone())),
            dearrow: Arc::new(DeArrowClient::new(relay_config.clone())),
            max_dearrow_ids: relay_config.max_dearrow_ids,
        }))
        .nest(
            "/proxy",
            proxy::router(ProxyState {
                client,
                config: proxy_config,
            }),
        )
}
