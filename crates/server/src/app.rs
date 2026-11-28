//! The axum router of the server.

use std::sync::Arc;
use std::time::Duration;

use api::AccountsSettings;
use api::ApiState;
use api::ChannelFeedCache;
use api::ChatHub;
use api::InboundLimits;
use api::preflight;
use api::router as api_router;
use axum::Router;
use axum::middleware;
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
pub fn app<E>(config: &ServerConfig, extractor: E, relay_config: RelayConfig) -> Router
where
    E: Extractor + Send + Sync + 'static,
{
    app_with_database(config, extractor, relay_config, None)
}

/// The axum router of the server: `/healthcheck`, the public API and the
/// proxy under `/proxy`; `database` attaches the account database.
pub fn app_with_database<E>(
    config: &ServerConfig,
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
    // The client is built here, where the allowlist is known, so the
    // redirect policy can check it.
    let client = proxy::client(&proxy_config.allowed_domains);
    let state = build_api_state(config, extractor, relay_config, database);
    Router::new()
        .route("/healthcheck", get(|| async { "OK" }))
        .merge(api_router(state.clone()))
        .merge(web::router(state))
        .nest(
            "/proxy",
            proxy::router(ProxyState {
                client,
                config: proxy_config,
            }),
        )
        .layer(middleware::from_fn(preflight))
}

/// Builds the API state (extractor, relays, limits, Twitch source, chat
/// hub); `app_with_database` uses it, and tests can adjust the result — e.g.
/// [`api::ApiState::with_chat_hub`] with a fake connector — before handing it
/// to [`api::router`].
pub fn build_api_state<E>(
    config: &ServerConfig,
    extractor: E,
    relay_config: RelayConfig,
    database: Option<db::Db>,
) -> ApiState<E>
where
    E: Extractor + Send + Sync + 'static,
{
    let limits = InboundLimits::new(config.limits.to_limits_config());
    if limits.enabled() {
        tokio::spawn(limits_retention(limits.clone()));
    }
    let twitch_source = Arc::new(api::TwitchSource::web());
    ApiState {
        extractor: Arc::new(extractor),
        public_url_proxy_base: config.public_url.proxy_base(),
        public_url: config.public_url.base(),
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
        twitch: Arc::clone(&twitch_source),
        chat_hub: ChatHub::new(),
        vod_chat: Arc::new(api::TwitchVodChat::new(Arc::clone(&twitch_source))),
        vod_chat_cache: api::VodChatCache::new(),
        chat_assets: api::ChatAssetsCache::new(Arc::new(api::TwitchChatAssets::new(Arc::clone(
            &twitch_source,
        )))),
    }
    .with_db(database)
    .with_accounts(AccountsSettings {
        registration_enabled: config.accounts.registration_enabled,
        session_ttl_secs: i64::from(config.accounts.session_ttl_days) * SECONDS_PER_DAY,
    })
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
