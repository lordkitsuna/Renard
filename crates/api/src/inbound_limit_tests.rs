//! Unit tests for the limiter key: the forwarded headers count only from
//! a trusted local proxy (a Unix-socket connection, a loopback peer, or
//! a TCP peer when the setting is on), never from a direct public peer.

use std::net::{IpAddr, SocketAddr};

use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::Request;

use super::ClientKey;
use crate::client_addr::UnixPeer;

/// A request with the given TCP peer, Unix-socket marker and headers.
fn request(peer: Option<IpAddr>, unix: bool, headers: &[(&str, &str)]) -> Request<Body> {
    let mut builder = Request::builder();
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let mut request = builder.body(Body::empty()).expect("request builds");
    if unix {
        request.extensions_mut().insert(UnixPeer);
    }
    if let Some(peer) = peer {
        request
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::new(peer, 12345)));
    }
    request
}

fn ip(text: &str) -> IpAddr {
    text.parse().expect("parses an IP")
}

#[test]
fn forwarded_for_ignored_from_public_peer() {
    let request = request(
        Some(ip("203.0.113.7")),
        false,
        &[("x-forwarded-for", "1.2.3.4")],
    );
    assert_eq!(
        super::client_key(&request, false),
        ClientKey::Addr(ip("203.0.113.7")),
        "a public peer cannot choose its own key"
    );
}

#[test]
fn forwarded_for_used_from_private_proxy_peer() {
    let request = request(
        Some(ip("192.168.1.10")),
        false,
        &[("x-forwarded-for", "1.2.3.4")],
    );
    assert_eq!(
        super::client_key(&request, true),
        ClientKey::Addr(ip("1.2.3.4")),
        "a trusted proxy's header is trusted"
    );
}

#[test]
fn forwarded_for_used_from_loopback_peer() {
    let request = request(
        Some(ip("127.0.0.1")),
        false,
        &[("x-forwarded-for", "1.2.3.4")],
    );
    assert_eq!(
        super::client_key(&request, true),
        ClientKey::Addr(ip("1.2.3.4")),
        "a loopback proxy's header is trusted"
    );
}

#[test]
fn forwarded_for_ignored_when_trust_off() {
    let request = request(
        Some(ip("192.168.1.10")),
        false,
        &[("x-forwarded-for", "1.2.3.4")],
    );
    assert_eq!(
        super::client_key(&request, false),
        ClientKey::Addr(ip("192.168.1.10")),
        "with the flag off a non-loopback peer's own address is the key"
    );
}

#[test]
fn real_ip_follows_same_rule() {
    let public = request(Some(ip("203.0.113.7")), false, &[("x-real-ip", "1.2.3.4")]);
    assert_eq!(
        super::client_key(&public, false),
        ClientKey::Addr(ip("203.0.113.7")),
        "a public peer cannot choose its own key"
    );
    let loopback = request(Some(ip("127.0.0.1")), false, &[("x-real-ip", "1.2.3.4")]);
    assert_eq!(
        super::client_key(&loopback, true),
        ClientKey::Addr(ip("1.2.3.4")),
        "a loopback proxy's header is trusted"
    );
}

#[test]
fn unix_connection_trusts_forwarded_headers() {
    let request = request(None, true, &[("x-forwarded-for", "1.2.3.4")]);
    assert_eq!(
        super::client_key(&request, true),
        ClientKey::Addr(ip("1.2.3.4")),
        "a unix-socket connection is a local proxy and its headers count"
    );
}

#[test]
fn no_connection_info_shares_unknown_key() {
    let request = request(None, false, &[]);
    assert_eq!(
        super::client_key(&request, true),
        ClientKey::Unknown,
        "a request with no resolvable client shares one bucket"
    );
}

#[test]
fn api_key_requests_get_their_own_buckets() {
    let peer = ip("203.0.113.7");
    let key_a = super::client_key(
        &request(Some(peer), false, &[("authorization", "Key rpk_aaaa")]),
        false,
    );
    let key_b = super::client_key(
        &request(Some(peer), false, &[("authorization", "Key rpk_bbbb")]),
        false,
    );
    let address = super::client_key(&request(Some(peer), false, &[]), false);
    assert!(
        matches!(key_a, ClientKey::ApiKey(_)),
        "a request with a key gets a key bucket"
    );
    assert_ne!(key_a, key_b, "two keys never share a bucket");
    assert_eq!(
        address,
        ClientKey::Addr(peer),
        "plain requests stay per-address"
    );
    assert_ne!(key_a, address, "a key does not consume the address bucket");
}

#[test]
fn non_key_authorization_stays_per_address() {
    let peer = ip("203.0.113.7");
    for value in ["Bearer tok", "tok", "Key ", "keyless"] {
        let key = super::client_key(
            &request(Some(peer), false, &[("authorization", value)]),
            false,
        );
        assert_eq!(key, ClientKey::Addr(peer), "no key bucket for {value:?}");
    }
}

#[test]
fn only_validated_keys_get_their_own_bucket() {
    let limits = super::InboundLimits::new(super::LimitsConfig::default());
    let bucket = |key: &str| match super::client_key(
        &request(
            Some(ip("203.0.113.7")),
            false,
            &[("authorization", &format!("Key {key}"))],
        ),
        false,
    ) {
        ClientKey::ApiKey(bucket) => bucket,
        other => panic!("expected a key bucket, got {other:?}"),
    };
    assert!(
        !limits.knows_key(&bucket("rpk_made_up")),
        "a key nobody validated does not get a bucket of its own"
    );
    limits.note_valid_key("rpk_real");
    assert!(limits.knows_key(&bucket("rpk_real")));
    assert!(!limits.knows_key(&bucket("rpk_other")));
}

/// fix-opensearch-limit: every upstream search route takes the search limit.
#[test]
fn the_search_routes_take_the_search_limit() {
    for path in [
        "/search",
        "/nextpage/search",
        "/suggestions",
        "/opensearch/suggestions",
    ] {
        assert!(super::is_search_path(path), "{path}");
    }
    for path in ["/streams/x", "/trending", "/search/x"] {
        assert!(!super::is_search_path(path), "{path}");
    }
}

/// decisions-d: the no-account feed and subscriptions routes take their
/// own limit; the account feed and other paths do not.
#[test]
fn the_unauthenticated_feed_routes_take_their_own_limit() {
    for path in [
        "/feed/unauthenticated",
        "/feed/unauthenticated/rss",
        "/subscriptions/unauthenticated",
    ] {
        assert!(super::is_unauthenticated_feed_path(path), "{path}");
    }
    for path in [
        "/feed",
        "/feed/rss",
        "/subscriptions",
        "/feed/unauthenticated/x",
    ] {
        assert!(!super::is_unauthenticated_feed_path(path), "{path}");
    }
}

#[test]
fn the_unauthenticated_feed_limit_allows_a_small_burst() {
    let limits = super::InboundLimits::new(super::LimitsConfig::default());
    for _ in 0..super::UNAUTHENTICATED_FEED_BURST {
        assert!(
            limits
                .unauthenticated_feed
                .check_key(&ClientKey::Unknown)
                .is_ok(),
            "inside the burst"
        );
    }
    let refused = limits.unauthenticated_feed.check_key(&ClientKey::Unknown);
    let Err(not_until) = refused else {
        panic!("the request past the burst is refused");
    };
    let wait = super::retry_after(not_until);
    assert!(
        wait > 0 && wait <= super::UNAUTHENTICATED_FEED_PERIOD.as_secs(),
        "Retry-After is at most one period: {wait}"
    );
}
