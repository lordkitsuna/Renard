//! The axum router of the server.

use std::sync::Arc;
use std::time::Duration;

use api::AccountsSettings;
use api::ApiState;
use api::ChannelFeedCache;
use api::InboundLimits;
use api::router as api_router;
use axum::Router;
use axum::routing::get;

use extractor::Extractor;
use proxy::ProxyConfig;
use proxy::ProxyState;
use relay::DeArrowClient;
use relay::RelayConfig;
use relay::RydClient;
use relay::SponsorBlockClient;

use crate::server_config::ServerConfig;

const SECONDS_PER_DAY: i64 = 86_400;

/// The axum router of the server without an account database; startup calls
/// [`app_with_database`] with the connected database instead.
pub fn app<E>(
    config: &ServerConfig,
    client: reqwest::Client,
    extractor: E,
    relay_config: RelayConfig,
) -> Router
where
    E: Extractor + Send + Sync + 'static,
{
    app_with_database(config, client, extractor, relay_config, None)
}

/// The axum router of the server: `/healthcheck`, the public API and the
/// proxy under `/proxy`; `database` attaches the account database.
pub fn app_with_database<E>(
    config: &ServerConfig,
    client: reqwest::Client,
    extractor: E,
    relay_config: RelayConfig,
    database: Option<db::Db>,
) -> Router
where
    E: Extractor + Send + Sync + 'static,
{
    let proxy_config = ProxyConfig {
        hash_secret: config.proxy.hash_secret.clone(),
        ..ProxyConfig::default()
    };
    let limits = InboundLimits::new(config.limits.to_limits_config());
    if limits.enabled() {
        tokio::spawn(limits_retention(limits.clone()));
    }
    Router::new()
        .route("/healthcheck", get(|| async { "OK" }))
        .merge(api_router(
            ApiState {
                extractor: Arc::new(extractor),
                public_url_proxy_base: config.public_url.proxy_base(),
                hash_secret: config.proxy.hash_secret.clone(),
                sponsorblock: Arc::new(SponsorBlockClient::new(relay_config.clone())),
                dearrow: Arc::new(DeArrowClient::new(relay_config.clone())),
                ryd: Arc::new(RydClient::new(relay_config.clone())),
                max_dearrow_ids: relay_config.max_dearrow_ids,
                limits,
                login_limiter: Arc::new(Default::default()),
                db: None,
                accounts: AccountsSettings::default(),
                feed_cache: ChannelFeedCache::new(),
            }
            .with_db(database)
            .with_accounts(AccountsSettings {
                registration_enabled: config.accounts.registration_enabled,
                session_ttl_secs: i64::from(config.accounts.session_ttl_days) * SECONDS_PER_DAY,
            }),
        ))
        .nest(
            "/proxy",
            proxy::router(ProxyState {
                client,
                config: proxy_config,
            }),
        )
}

/// Periodically evicts the inbound-limiter entries of clients we have not
/// seen recently.
async fn limits_retention(limits: InboundLimits) {
    let mut interval = tokio::time::interval(Duration::from_secs(60));
    loop {
        interval.tick().await;
        limits.retain_recent();
    }
}
