//! Inbound per-client rate limits for the public API: one general limiter
//! and one stricter limiter for the search routes, keyed by client IP.

use std::net::{IpAddr, SocketAddr};
use std::num::NonZeroU32;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::{ConnectInfo, State};
use axum::http::Request;
use axum::middleware::Next;
use axum::response::Response;
use governor::DefaultKeyedRateLimiter;
use governor::NotUntil;
use governor::Quota;
use governor::RateLimiter;
use governor::clock::{Clock, DefaultClock, QuantaInstant};

use crate::api_error::ApiError;
use crate::login_limit::PeerAddr;

/// The runtime inbound rate limits.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LimitsConfig {
    /// Whether the inbound limits are enforced at all.
    pub enabled: bool,
    /// Sustained requests per second per client, non-search routes.
    pub general_per_second: u32,
    /// Burst allowance above the sustained rate, non-search routes.
    pub general_burst: u32,
    /// Sustained requests per second per client, the search routes.
    pub search_per_second: u32,
    /// Burst allowance above the sustained rate, the search routes.
    pub search_burst: u32,
    /// Whether `X-Forwarded-For` / `X-Real-IP` name the client; the
    /// headers count only when the peer is private or loopback.
    pub trust_forwarded_for: bool,
}

impl Default for LimitsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            general_per_second: 30,
            general_burst: 120,
            search_per_second: 5,
            search_burst: 20,
            trust_forwarded_for: false,
        }
    }
}

/// The client a request is attributed to: its IP address, or one shared key
/// for Unix-socket connections that carry no peer address.
#[derive(Clone, Debug, Hash, Eq, PartialEq)]
enum ClientKey {
    Addr(IpAddr),
    Unix,
}

/// The inbound rate limiters.
#[derive(Clone)]
pub struct InboundLimits {
    enabled: bool,
    trust_forwarded_for: bool,
    general: Arc<DefaultKeyedRateLimiter<ClientKey>>,
    search: Arc<DefaultKeyedRateLimiter<ClientKey>>,
}

impl InboundLimits {
    /// The limiters for the given config.
    pub fn new(config: LimitsConfig) -> Self {
        Self {
            enabled: config.enabled,
            trust_forwarded_for: config.trust_forwarded_for,
            general: Arc::new(RateLimiter::keyed(quota(
                config.general_per_second,
                config.general_burst,
            ))),
            search: Arc::new(RateLimiter::keyed(quota(
                config.search_per_second,
                config.search_burst,
            ))),
        }
    }

    /// Whether the limits are enforced at all.
    pub fn enabled(&self) -> bool {
        self.enabled
    }

    /// Evict the entries of clients we have not seen recently.
    pub fn retain_recent(&self) {
        self.general.retain_recent();
        self.search.retain_recent();
    }
}

/// The middleware enforcing the inbound limits: once a client has used up
/// its quota, the request gets 429 with a `Retry-After` header.
pub async fn limit(
    State(limits): State<InboundLimits>,
    request: Request<Body>,
    next: Next,
) -> Response {
    if !limits.enabled {
        return next.run(request).await;
    }
    let path = request.uri().path();
    if path == "/healthcheck" || path.starts_with("/proxy") {
        return next.run(request).await;
    }
    let limiter = if path == "/search" || path == "/nextpage/search" || path == "/suggestions" {
        &limits.search
    } else {
        &limits.general
    };
    let key = client_key(&request, limits.trust_forwarded_for);
    if let Err(not_until) = limiter.check_key(&key) {
        return ApiError::too_many_requests(retry_after(not_until));
    }
    next.run(request).await
}

/// The client a request is attributed to: the forwarded address when the
/// headers are trusted and the peer is private or loopback (else the peer
/// address), or the shared Unix key for connections without a peer.
fn client_key(request: &Request<Body>, trust_forwarded_for: bool) -> ClientKey {
    let peer_ip = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|ConnectInfo(addr)| addr.ip());
    if trust_forwarded_for
        && crate::web_session::trusted_peer(&PeerAddr(peer_ip))
        && let Some(ip) = forwarded_address(request)
    {
        return ClientKey::Addr(ip);
    }
    peer_ip.map(ClientKey::Addr).unwrap_or(ClientKey::Unix)
}

/// The client address the trusted forwarding headers name, if any:
/// `X-Forwarded-For` (last address) then `X-Real-IP`.
fn forwarded_address(request: &Request<Body>) -> Option<IpAddr> {
    let value = request
        .headers()
        .get("x-forwarded-for")
        .or_else(|| request.headers().get("x-real-ip"))?;
    let text = value.to_str().ok()?;
    header_address(text)
}

/// The last address of a forwarding-header value, `ip` or `ip:port`.
fn header_address(value: &str) -> Option<IpAddr> {
    let last = value.rsplit(',').next()?.trim();
    if let Ok(ip) = last.parse() {
        return Some(ip);
    }
    let address = last.rsplit_once(':')?.0;
    address.parse().ok()
}

/// A governor quota for the given per-second rate and burst.
fn quota(per_second: u32, burst: u32) -> Quota {
    Quota::per_second(NonZeroU32::new(per_second).expect("limits: per_second must be positive"))
        .allow_burst(NonZeroU32::new(burst).expect("limits: burst must be positive"))
}

/// The whole seconds (at least one) a client must wait before the next
/// request of its kind.
fn retry_after(not_until: NotUntil<QuantaInstant>) -> u64 {
    let wait = not_until.wait_time_from(DefaultClock::default().now());
    wait.as_secs_f64().ceil().max(1.0) as u64
}

#[cfg(test)]
#[path = "inbound_limit_tests.rs"]
mod tests;
