//! The axum router of the server.

use std::sync::Arc;
use std::time::Duration;

use api::AccountsSettings;
use api::ApiState;
use api::ChannelFeedCache;
use api::ChatHub;
use api::InboundLimits;
use api::TwitchChatSender;
use api::TwitchOAuthClient;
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
    // One popular-image cache per app (owner 12-14).
    let image_cache = proxy::image_cache::ImageCache::with_megabytes(
        config
            .proxy
            .image_cache_mb
            .unwrap_or(crate::server_config::DEFAULT_IMAGE_CACHE_MB),
    );
    // The client is built here, where the allowlist is known, so the
    // redirect policy can check it.
    let client = proxy::client(&proxy_config.allowed_domains);
    api::mark_started();
    let state = build_api_state(config, extractor, relay_config, database);
    // The SABR stream table's idle sweep (yt-sabr-3b): like the cache
    // sweep, the task lives as long as the server process.
    state.sabr.spawn_sweep();
    // The session keeper's write-back (sabr-web-1): lives as long as the
    // server process, like the sweep.
    if let Some(keeper) = state.youtube_cookies.keeper().cloned() {
        api::spawn_session_keep(state.clone(), keeper);
    }
    let gate_state = config.accounts.login_required.then(|| state.clone());
    let router = Router::new()
        .route("/healthcheck", get(|| async { "OK" }))
        .merge(api_router(state.clone()))
        .merge(web::router(state))
        .nest(
            "/proxy",
            proxy::router(ProxyState {
                client,
                config: proxy_config,
                image_cache: image_cache.map(std::sync::Arc::new),
            }),
        );
    // `[accounts] login_required`: nobody without a Renard login (the
    // gate runs inside the CORS preflight answer and the access log).
    let router = match gate_state {
        Some(gate_state) => router.layer(middleware::from_fn_with_state(
            gate_state,
            api::login_gate::login_gate::<E>,
        )),
        None => router,
    };
    router
        // Outside the gate: the gate's session lookup is the one the
        // handler and the cookie re-scoping reuse (decisions-d).
        .layer(middleware::from_fn(api::session_memo::with_session_memo))
        .layer(middleware::from_fn(preflight))
        .layer(middleware::from_fn(access_log))
}

/// One access line per request: method, path (never the query string),
/// status and latency in milliseconds, at [`crate::logging::access_level`].
/// Headers, cookies, tokens and bodies are never passed to the logger.
async fn access_log(
    request: axum::extract::Request,
    next: middleware::Next,
) -> axum::response::Response {
    // Only the path is kept: the query string (often kilobytes on proxy
    // URLs) is never logged, so it is not copied either.
    let method = request.method().clone();
    let path = request.uri().path().to_owned();
    let started = std::time::Instant::now();
    let response = next.run(request).await;
    let status = response.status().as_u16();
    let latency_ms = started.elapsed().as_millis();
    crate::logging::access(method.as_str(), &path, status, latency_ms);
    response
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
    let twitch_send = twitch_chat_sender(config, database.as_ref(), &twitch_source);
    // What the extractor really uses: IOS while botguard is off or
    // unusable, whatever the config names (the session identity must
    // match the player response, sabr-ladder-1).
    let sabr_client = extractor.sabr_player_client();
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
        youtube_chat_hub: ChatHub::youtube(),
        vod_chat: Arc::new(api::TwitchVodChat::new(Arc::clone(&twitch_source))),
        vod_chat_cache: api::VodChatCache::new(),
        chat_assets: api::ChatAssetsCache::new(Arc::new(api::TwitchChatAssets::new(Arc::clone(
            &twitch_source,
        )))),
        twitch_send: None,
        twitch_links: api::TwitchLinkStore::new(),
        send_limiter: Arc::new(api::SendLimiter::new()),
        client_caps: api::ClientCaps::default(),
        youtube_cookies: match config.session_keeper() {
            Some(keeper) => {
                api::YouTubeCookies::new(youtube_cookie_key(config)).with_keeper(keeper)
            }
            None => api::YouTubeCookies::new(youtube_cookie_key(config)),
        },
        twitch_sessions: api::TwitchSessions::new(twitch_session_key(config)),
        sabr: Arc::new(api::SabrServe::new(
            config.proxy.sabr.table_limits(),
            config.proxy.sabr.prefer,
            sabr_client,
        )),
    }
    .with_db(database)
    .with_twitch_send(twitch_send)
    .with_accounts(AccountsSettings {
        registration_enabled: config.accounts.registration_enabled,
        session_ttl_secs: i64::from(config.accounts.session_ttl_days) * SECONDS_PER_DAY,
    })
}

/// The production Twitch chat sender: only with a database and a derived
/// token key; `None` disables linking and sending (the routes answer 503).
/// Nothing here ever logs the key or any token.
fn twitch_chat_sender(
    config: &ServerConfig,
    database: Option<&db::Db>,
    twitch: &Arc<api::TwitchSource>,
) -> Option<Arc<dyn api::TwitchChatSend>> {
    let key = twitch_token_key(config)?;
    let database = database?;
    Some(Arc::new(TwitchChatSender::new(
        Arc::new(TwitchOAuthClient::web()),
        Arc::clone(twitch),
        Arc::new(database.clone()),
        Arc::new(key),
    )))
}

/// The token-encryption key: `[twitch] token_key` when set, else the legacy
/// `[proxy] hash_secret` under a different derivation domain, else `None`.
fn twitch_token_key(config: &ServerConfig) -> Option<db::TokenKey> {
    if let Some(secret) = config
        .twitch
        .token_key
        .as_deref()
        .filter(|secret| !secret.is_empty())
    {
        return Some(db::TokenKey::derive(secret, db::TOKEN_KEY_DOMAIN));
    }
    config
        .proxy
        .hash_secret
        .as_deref()
        .filter(|secret| !secret.is_empty())
        .map(|secret| db::TokenKey::derive(secret, db::HASH_SECRET_DOMAIN))
}

/// The YouTube cookie sealing key (yt-auth-3, owner-approved): derived from
/// the same secret as the Twitch key (`[twitch] token_key`, else `[proxy]
/// hash_secret`) under YouTube's own domain labels, so the two keys never
/// coincide; `None` turns the cookie routes off.
fn youtube_cookie_key(config: &ServerConfig) -> Option<db::TokenKey> {
    if let Some(secret) = config
        .twitch
        .token_key
        .as_deref()
        .filter(|secret| !secret.is_empty())
    {
        return Some(db::TokenKey::derive(secret, db::YOUTUBE_COOKIE_KEY_DOMAIN));
    }
    config
        .proxy
        .hash_secret
        .as_deref()
        .filter(|secret| !secret.is_empty())
        .map(|secret| db::TokenKey::derive(secret, db::YOUTUBE_COOKIE_HASH_SECRET_DOMAIN))
}

/// The sealing key of the stored Twitch session tokens (ad-free viewing):
/// derived from `[twitch] token_key`, else from `[proxy] hash_secret`
/// (each with its own domain); `None` keeps the feature off.
fn twitch_session_key(config: &ServerConfig) -> Option<db::TokenKey> {
    if let Some(secret) = config
        .twitch
        .token_key
        .as_deref()
        .filter(|secret| !secret.is_empty())
    {
        return Some(db::TokenKey::derive(secret, db::TWITCH_SESSION_KEY_DOMAIN));
    }
    config
        .proxy
        .hash_secret
        .as_deref()
        .filter(|secret| !secret.is_empty())
        .map(|secret| db::TokenKey::derive(secret, db::TWITCH_SESSION_HASH_SECRET_DOMAIN))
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
