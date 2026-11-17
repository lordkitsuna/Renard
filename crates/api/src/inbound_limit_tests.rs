//! Unit tests for the limiter key: the forwarded headers count only when
//! the peer is private or loopback, never from a public peer.

use std::net::{IpAddr, SocketAddr};

use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::Request;

use super::ClientKey;

/// A request with the given peer (absent: a Unix-socket connection) and
/// headers.
fn request(peer: Option<IpAddr>, headers: &[(&str, &str)]) -> Request<Body> {
    let mut builder = Request::builder();
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let mut request = builder.body(Body::empty()).expect("request builds");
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
    let request = request(Some(ip("203.0.113.7")), &[("x-forwarded-for", "1.2.3.4")]);
    assert_eq!(
        super::client_key(&request, true),
        ClientKey::Addr(ip("203.0.113.7")),
        "a public peer cannot choose its own key"
    );
}

#[test]
fn forwarded_for_used_from_private_peer() {
    let request = request(Some(ip("192.168.1.10")), &[("x-forwarded-for", "1.2.3.4")]);
    assert_eq!(
        super::client_key(&request, true),
        ClientKey::Addr(ip("1.2.3.4")),
        "a private proxy's header is trusted"
    );
}

#[test]
fn forwarded_for_used_from_loopback_peer() {
    let request = request(Some(ip("127.0.0.1")), &[("x-forwarded-for", "1.2.3.4")]);
    assert_eq!(
        super::client_key(&request, true),
        ClientKey::Addr(ip("1.2.3.4")),
        "a loopback proxy's header is trusted"
    );
}

#[test]
fn forwarded_for_ignored_when_trust_off() {
    let request = request(Some(ip("192.168.1.10")), &[("x-forwarded-for", "1.2.3.4")]);
    assert_eq!(
        super::client_key(&request, false),
        ClientKey::Addr(ip("192.168.1.10")),
        "with the flag off the peer address is always the key"
    );
}

#[test]
fn real_ip_follows_same_rule() {
    let public = request(Some(ip("203.0.113.7")), &[("x-real-ip", "1.2.3.4")]);
    assert_eq!(
        super::client_key(&public, true),
        ClientKey::Addr(ip("203.0.113.7")),
        "a public peer cannot choose its own key"
    );
    let loopback = request(Some(ip("127.0.0.1")), &[("x-real-ip", "1.2.3.4")]);
    assert_eq!(
        super::client_key(&loopback, true),
        ClientKey::Addr(ip("1.2.3.4")),
        "a loopback proxy's header is trusted"
    );
}

#[test]
fn unix_peer_ignores_forwarded_headers() {
    let request = request(None, &[("x-forwarded-for", "1.2.3.4")]);
    assert_eq!(
        super::client_key(&request, true),
        ClientKey::Unix,
        "a connection without a peer keeps the shared Unix key"
    );
}
