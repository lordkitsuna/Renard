//! Inbound rate limit tests: per-IP bursts, the stricter search limits, the
//! exempt paths, forwarded-IP keying (from the local proxy) and the shared
//! unknown bucket for requests without any peer address.

use std::net::{IpAddr, SocketAddr};

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode, header};
use extractor::ExtractError;
use extractor::Extractor;
use model::channel::{Channel, ChannelTabPage, StreamsPage};
use model::comments::CommentsPage;
use model::music_search::MusicSearchKind;
use model::playlist::Playlist;
use model::search::{SearchFilter, SearchResult};
use model::streams::Streams;
use model::video_id::VideoId;
use relay::RelayConfig;
use server::app::app;
use server::server_config::ServerConfig;
use tower::ServiceExt;

/// An extractor that fails every call, so the limit tests need no network.
struct StubExtractor;

impl Extractor for StubExtractor {
    async fn streams(&self, _video_id: &VideoId) -> Result<Streams, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn comments(&self, _video_id: &VideoId) -> Result<CommentsPage, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn comments_next(
        &self,
        _video_id: &VideoId,
        _nextpage: &str,
    ) -> Result<CommentsPage, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn search(
        &self,
        _query: &str,
        _filter: SearchFilter,
    ) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn search_next(&self, _token: &str) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn music_search(
        &self,
        _query: &str,
        _kind: MusicSearchKind,
    ) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn music_search_next(&self, _nextpage: &str) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn suggestions(&self, _query: &str) -> Result<Vec<String>, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn channel(&self, _id: &str) -> Result<Channel, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn channel_by_name(&self, _name: &str) -> Result<Channel, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn channel_next(&self, _id: &str, _nextpage: &str) -> Result<StreamsPage, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn channel_tab(
        &self,
        _data: &str,
        _nextpage: Option<&str>,
    ) -> Result<ChannelTabPage, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn playlist(&self, _id: &str) -> Result<Playlist, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn playlist_next(&self, _id: &str, _nextpage: &str) -> Result<StreamsPage, ExtractError> {
        Err(ExtractError::NotFound)
    }
}

/// A config with every limit field overridden.
fn limits(
    enabled: bool,
    general_per_second: u32,
    general_burst: u32,
    search_per_second: u32,
    search_burst: u32,
    trust_forwarded_for: bool,
) -> ServerConfig {
    let mut config = ServerConfig::default();
    config.limits.enabled = enabled;
    config.limits.general_per_second = general_per_second;
    config.limits.general_burst = general_burst;
    config.limits.search_per_second = search_per_second;
    config.limits.search_burst = search_burst;
    config.limits.trust_forwarded_for = trust_forwarded_for;
    config
}

/// The router the limit tests run their requests through, so that the
/// limiter state carries over from one request to the next.
fn build_router(config: &ServerConfig) -> Router {
    app(config, StubExtractor, RelayConfig::default())
}

/// One request through the router; `peer` is the TCP peer address, `None`
/// stands for a Unix-socket connection without one.
async fn request(
    router: &Router,
    path: &str,
    peer: Option<IpAddr>,
    headers: Vec<(header::HeaderName, String)>,
) -> axum::http::Response<Body> {
    let mut builder = Request::builder().uri(path);
    for (name, value) in headers {
        builder = builder.header(name, value);
    }
    let mut request = builder.body(Body::empty()).expect("request builds");
    if let Some(peer) = peer {
        request
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::new(peer, 12345)));
    }
    router
        .clone()
        .oneshot(request)
        .await
        .expect("request succeeds")
}

async fn status(router: &Router, path: &str, peer: IpAddr) -> StatusCode {
    request(router, path, Some(peer), vec![]).await.status()
}

/// The peer address the limit tests send requests from.
fn peer(address: &str) -> IpAddr {
    address.parse().expect("parses an IP")
}

#[tokio::test]
async fn general_burst_is_allowed_then_429_with_retry_after() {
    let config = limits(true, 1, 5, 1, 20, false);
    let router = build_router(&config);
    let client = peer("10.0.0.1");
    for _ in 0..5 {
        assert_eq!(
            status(&router, "/trending", client).await,
            StatusCode::OK,
            "the burst is allowed"
        );
    }
    let response = request(&router, "/trending", Some(client), vec![]).await;
    assert_eq!(
        response.status(),
        StatusCode::TOO_MANY_REQUESTS,
        "the 6th request from the same IP is limited"
    );
    let retry_after = response
        .headers()
        .get(header::RETRY_AFTER)
        .expect("Retry-After is set");
    assert!(
        retry_after
            .to_str()
            .expect("Retry-After is ASCII")
            .parse::<u64>()
            .expect("Retry-After is numeric")
            > 0,
        "Retry-After is a positive number of seconds"
    );
    let body = to_bytes(response.into_body(), 64 * 1024)
        .await
        .expect("the body reads");
    let json: serde_json::Value = serde_json::from_slice(&body).expect("the body is JSON");
    assert_eq!(json["error"], "too_many_requests");
    assert_eq!(json["message"], "too many requests, slow down");
    let other = peer("10.0.0.2");
    assert_eq!(
        status(&router, "/trending", other).await,
        StatusCode::OK,
        "another IP is unaffected"
    );
}

#[tokio::test]
async fn the_search_routes_use_their_own_stricter_quota() {
    let config = limits(true, 1, 100, 1, 2, false);
    let router = build_router(&config);
    let client = peer("10.0.0.1");
    assert_ne!(
        status(&router, "/search", client).await,
        StatusCode::TOO_MANY_REQUESTS
    );
    assert_ne!(
        status(&router, "/search", client).await,
        StatusCode::TOO_MANY_REQUESTS
    );
    assert_eq!(
        status(&router, "/search", client).await,
        StatusCode::TOO_MANY_REQUESTS,
        "the 3rd search exceeds the search burst"
    );
    for _ in 0..3 {
        assert_ne!(
            status(&router, "/trending", client).await,
            StatusCode::TOO_MANY_REQUESTS,
            "the general quota is untouched by search"
        );
    }
}

/// decisions-d: the no-account feed and subscriptions routes (each can
/// fetch up to 500 channels) share a burst of 6 per client, far below the
/// general one, and answer 429 with `Retry-After` past it.
#[tokio::test]
async fn the_unauthenticated_feed_routes_use_the_strictest_quota() {
    let config = limits(true, 100, 1000, 100, 1000, false);
    let router = build_router(&config);
    let client = peer("10.0.0.1");
    let paths = [
        "/feed/unauthenticated?channels=x",
        "/feed/unauthenticated/rss?channels=x",
        "/subscriptions/unauthenticated?channels=x",
    ];
    for path in paths.iter().cycle().take(6) {
        assert_ne!(
            status(&router, path, client).await,
            StatusCode::TOO_MANY_REQUESTS,
            "{path} is inside the burst"
        );
    }
    for path in paths {
        let response = request(&router, path, Some(client), vec![]).await;
        assert_eq!(
            response.status(),
            StatusCode::TOO_MANY_REQUESTS,
            "{path} past the shared burst is limited"
        );
        assert!(
            response.headers().contains_key(header::RETRY_AFTER),
            "{path}: Retry-After is set"
        );
    }
    assert_ne!(
        status(&router, "/trending", client).await,
        StatusCode::TOO_MANY_REQUESTS,
        "the general quota is untouched by the feed routes"
    );
    assert_ne!(
        status(
            &router,
            "/feed/unauthenticated?channels=x",
            peer("10.0.0.2")
        )
        .await,
        StatusCode::TOO_MANY_REQUESTS,
        "another client has a burst of its own"
    );
}

#[tokio::test]
async fn healthcheck_and_proxy_are_never_limited() {
    let config = limits(true, 1, 1, 1, 1, false);
    let router = build_router(&config);
    let client = peer("10.0.0.1");
    for _ in 0..3 {
        assert_eq!(
            status(&router, "/healthcheck", client).await,
            StatusCode::OK
        );
    }
    for _ in 0..3 {
        assert_ne!(
            status(&router, "/proxy/nosuch", client).await,
            StatusCode::TOO_MANY_REQUESTS
        );
    }
}

#[tokio::test]
async fn forwarded_for_is_ignored_unless_trusted() {
    let client = peer("10.0.0.1");
    let other = peer("10.0.0.2");
    let header = vec![(
        header::HeaderName::from_static("x-forwarded-for"),
        "9.9.9.9".to_string(),
    )];
    // Untrusted: the peer address is the key, so each peer gets its burst.
    let config = limits(true, 1, 1, 1, 20, false);
    let router = build_router(&config);
    assert_eq!(status(&router, "/trending", client).await, StatusCode::OK);
    assert_eq!(status(&router, "/trending", other).await, StatusCode::OK);
    // Trusted: the last forwarded address is the key, so the second peer is
    // limited although it has not sent a request of its own.
    let config = limits(true, 1, 1, 1, 20, true);
    let router = build_router(&config);
    let first = request(&router, "/trending", Some(client), header.clone()).await;
    assert_eq!(first.status(), StatusCode::OK);
    let second = request(&router, "/trending", Some(other), header).await;
    assert_eq!(
        second.status(),
        StatusCode::TOO_MANY_REQUESTS,
        "the trusted forwarded address is the key"
    );
}

#[tokio::test]
async fn trusted_xff_uses_the_last_address_and_real_ip_falls_back() {
    let config = limits(true, 1, 1, 1, 20, true);
    let router = build_router(&config);
    let client = peer("10.0.0.1");
    let other = peer("10.0.0.2");
    let chain = vec![(
        header::HeaderName::from_static("x-forwarded-for"),
        "1.1.1.1, 2.2.2.2".to_string(),
    )];
    assert_eq!(
        request(&router, "/trending", Some(client), chain.clone())
            .await
            .status(),
        StatusCode::OK
    );
    // The last address of the chain (2.2.2.2) is the key.
    assert_eq!(
        request(&router, "/trending", Some(client), chain)
            .await
            .status(),
        StatusCode::TOO_MANY_REQUESTS,
        "the last XFF address is the key"
    );
    let real = vec![(
        header::HeaderName::from_static("x-real-ip"),
        "8.8.8.8".to_string(),
    )];
    assert_eq!(
        request(&router, "/trending", Some(client), real.clone())
            .await
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        request(&router, "/trending", Some(other), real)
            .await
            .status(),
        StatusCode::TOO_MANY_REQUESTS,
        "X-Real-IP is the key when XFF is absent"
    );
}

#[tokio::test]
async fn disabled_limits_never_429() {
    let config = limits(false, 1, 1, 1, 1, false);
    let router = build_router(&config);
    let client = peer("10.0.0.1");
    for _ in 0..5 {
        assert_ne!(
            status(&router, "/trending", client).await,
            StatusCode::TOO_MANY_REQUESTS
        );
    }
}

#[tokio::test]
async fn requests_without_a_peer_address_share_one_key() {
    let config = limits(true, 1, 1, 1, 20, false);
    let router = build_router(&config);
    assert_eq!(
        request(&router, "/trending", None, vec![]).await.status(),
        StatusCode::OK
    );
    assert_eq!(
        request(&router, "/trending", None, vec![]).await.status(),
        StatusCode::TOO_MANY_REQUESTS,
        "requests without a peer address share one key"
    );
}

#[tokio::test]
async fn public_peer_cannot_spoof_the_forwarded_address() {
    // With the flag off, a non-loopback TCP peer is a direct client: its
    // forwarded headers are ignored and the peer address is the key.
    let config = limits(true, 1, 5, 1, 20, false);
    let router = build_router(&config);
    let client = peer("203.0.113.7");
    for value in ["1.1.1.1", "2.2.2.2", "3.3.3.3", "4.4.4.4", "5.5.5.5"] {
        let header = vec![(
            header::HeaderName::from_static("x-forwarded-for"),
            value.to_string(),
        )];
        assert_eq!(
            request(&router, "/trending", Some(client), header)
                .await
                .status(),
            StatusCode::OK,
            "each request of the burst is allowed"
        );
    }
    let header = vec![(
        header::HeaderName::from_static("x-forwarded-for"),
        "6.6.6.6".to_string(),
    )];
    assert_eq!(
        request(&router, "/trending", Some(client), header)
            .await
            .status(),
        StatusCode::TOO_MANY_REQUESTS,
        "the public peer stays limited under its own address"
    );
}
