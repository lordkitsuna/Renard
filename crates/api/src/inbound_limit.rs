//! Inbound per-client rate limits for the public API: one general limiter,
//! a stricter one for the search routes and a stricter one still for the
//! no-account feed and subscriptions routes, keyed by client IP —
//! except requests carrying an API key a lookup has found valid, which get
//! their own bucket (an unchecked key counts against its address).

use std::collections::HashSet;
use std::net::{IpAddr, SocketAddr};
use std::num::NonZeroU32;
use std::sync::{Arc, Mutex};
use std::time::Duration;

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
use crate::client_addr::{self, Peer, UnixPeer};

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
    /// Whether `X-Forwarded-For` / `X-Real-IP` name the client for TCP
    /// peers that are not loopback (`client_addr::resolve`). Unix-socket
    /// and loopback peers are always trusted; with this on, so is EVERY
    /// TCP peer, public addresses included, so the port must be reachable
    /// only by the proxy (a client that reaches it directly can then claim
    /// any address and dodge the per-address limits).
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

/// The client a request is attributed to: a request with an API key gets
/// its own bucket for the key, everything else its resolved client
/// address, or one shared key when the client cannot be resolved at all.
#[derive(Clone, Debug, Hash, Eq, PartialEq)]
enum ClientKey {
    Addr(IpAddr),
    ApiKey(String),
    Unknown,
}

/// The inbound rate limiters.
#[derive(Clone)]
pub struct InboundLimits {
    enabled: bool,
    trust_forwarded_for: bool,
    general: Arc<DefaultKeyedRateLimiter<ClientKey>>,
    search: Arc<DefaultKeyedRateLimiter<ClientKey>>,
    /// The no-account feed and subscriptions routes ([`is_unauthenticated_feed_path`]).
    unauthenticated_feed: Arc<DefaultKeyedRateLimiter<ClientKey>>,
    /// The bucket ids of API keys a lookup has found valid: only those get
    /// a bucket of their own. Any other `Authorization: Key` header counts
    /// against the client's address, so made-up keys cannot mint fresh
    /// buckets to dodge the limits.
    valid_keys: Arc<Mutex<HashSet<String>>>,
}

/// The most valid API keys remembered; past it the set starts over (a
/// household has a handful of keys, so this only bounds abuse).
const MAX_VALID_KEYS: usize = 1024;

/// Requests to the no-account feed and subscriptions routes one client
/// may send in a burst (decisions-d): each may make the server fetch up to
/// 500 channels, so these are limited far below the general routes.
const UNAUTHENTICATED_FEED_BURST: u32 = 6;
/// After the burst, one more such request per this period.
const UNAUTHENTICATED_FEED_PERIOD: Duration = Duration::from_secs(20);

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
            unauthenticated_feed: Arc::new(RateLimiter::keyed(unauthenticated_feed_quota())),
            valid_keys: Arc::new(Mutex::new(HashSet::new())),
        }
    }

    /// Records that `key` was found valid by a database lookup, so its
    /// requests get the key's own bucket from now on.
    pub fn note_valid_key(&self, key: &str) {
        let bucket = key_bucket(key);
        let mut keys = self.valid_keys.lock().unwrap_or_else(|e| e.into_inner());
        if keys.len() >= MAX_VALID_KEYS && !keys.contains(&bucket) {
            keys.clear();
        }
        keys.insert(bucket);
    }

    /// Whether a lookup has found the key behind `bucket` valid.
    fn knows_key(&self, bucket: &str) -> bool {
        self.valid_keys
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(bucket)
    }

    /// Whether the limits are enforced at all.
    pub fn enabled(&self) -> bool {
        self.enabled
    }

    /// Whether forwarded headers may name the client: unix-socket and
    /// loopback connections are always trusted, and the
    /// `trust_forwarded_for` setting adds non-loopback TCP peers.
    pub fn trust_forwarded_for(&self) -> bool {
        self.trust_forwarded_for
    }

    /// Evict the entries of clients we have not seen recently.
    pub fn retain_recent(&self) {
        self.general.retain_recent();
        self.search.retain_recent();
        self.unauthenticated_feed.retain_recent();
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
    let limiter = if is_search_path(path) {
        &limits.search
    } else if is_unauthenticated_feed_path(path) {
        &limits.unauthenticated_feed
    } else {
        &limits.general
    };
    let key = match client_key(&request, limits.trust_forwarded_for) {
        ClientKey::ApiKey(bucket) if !limits.knows_key(&bucket) => {
            address_key(&request, limits.trust_forwarded_for)
        }
        key => key,
    };
    if let Err(not_until) = limiter.check_key(&key) {
        return ApiError::too_many_requests(retry_after(not_until));
    }
    next.run(request).await
}

/// The client a request is attributed to: the address the shared rule
/// (`client_addr::resolve`) resolves for the request's peer and headers,
/// except for `Authorization: Key <key>` requests, which get a bucket of
/// their own for the key.
fn client_key(request: &Request<Body>, trust_forwarded_for: bool) -> ClientKey {
    if let Some(key) = crate::accounts::key_from_headers(request.headers()) {
        return ClientKey::ApiKey(key_bucket(key));
    }
    address_key(request, trust_forwarded_for)
}

/// The resolved client address of a request (ignoring any API key).
fn address_key(request: &Request<Body>, trust_forwarded_for: bool) -> ClientKey {
    let extensions = request.extensions();
    let peer = if extensions.get::<UnixPeer>().is_some() {
        Peer::Unix
    } else {
        match extensions.get::<ConnectInfo<SocketAddr>>() {
            Some(ConnectInfo(addr)) => Peer::Tcp(addr.ip()),
            None => Peer::Unknown,
        }
    };
    client_addr::resolve(peer, request.headers(), trust_forwarded_for)
        .client
        .map(ClientKey::Addr)
        .unwrap_or(ClientKey::Unknown)
}

/// The bucket id of an API key: hex of its sha256. It identifies the key
/// exactly (the table's unique index is on that hash) without making the
/// limiter depend on the database.
fn key_bucket(key: &str) -> String {
    auth::hash_token(key)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// A governor quota for the given per-second rate and burst.
fn quota(per_second: u32, burst: u32) -> Quota {
    Quota::per_second(NonZeroU32::new(per_second).expect("limits: per_second must be positive"))
        .allow_burst(NonZeroU32::new(burst).expect("limits: burst must be positive"))
}

/// The governor quota of the no-account feed and subscriptions routes.
fn unauthenticated_feed_quota() -> Quota {
    Quota::with_period(UNAUTHENTICATED_FEED_PERIOD)
        .expect("limits: the feed period is positive")
        .allow_burst(
            NonZeroU32::new(UNAUTHENTICATED_FEED_BURST)
                .expect("limits: the feed burst is positive"),
        )
}

/// The whole seconds (at least one) a client must wait before the next
/// request of its kind.
fn retry_after(not_until: NotUntil<QuantaInstant>) -> u64 {
    let wait = not_until.wait_time_from(DefaultClock::default().now());
    wait.as_secs_f64().ceil().max(1.0) as u64
}

/// The routes that cost an upstream search and take the stricter search
/// limit. fix-opensearch-limit: `/opensearch/suggestions` (the browser
/// search box) asks the same upstream as `/suggestions` but had only the
/// general limit.
fn is_search_path(path: &str) -> bool {
    matches!(
        path,
        "/search" | "/nextpage/search" | "/suggestions" | "/opensearch/suggestions"
    )
}

/// The no-account feed and subscriptions routes (Piped's, GET and POST,
/// and the feed's RSS form): each may fetch up to 500 channels upstream,
/// so they take their own, strictest limit.
fn is_unauthenticated_feed_path(path: &str) -> bool {
    matches!(
        path,
        "/feed/unauthenticated" | "/feed/unauthenticated/rss" | "/subscriptions/unauthenticated"
    )
}

#[cfg(test)]
#[path = "inbound_limit_tests.rs"]
mod tests;
