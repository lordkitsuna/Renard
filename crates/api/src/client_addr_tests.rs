//! Unit tests of the client-address rule: the forwarded headers count
//! only behind a Unix socket, a loopback TCP peer, or a non-loopback TCP
//! peer with the extra-trust flag on; never from a direct public peer.

use std::net::IpAddr;
use std::str::FromStr;

use axum::http::header::HeaderMap;

use super::{Peer, resolve};

/// A header map with the given name/value pairs.
fn headers(pairs: &[(&'static str, &'static str)]) -> HeaderMap {
    let mut map = HeaderMap::new();
    for (name, value) in pairs {
        map.insert(*name, value.parse().expect("header value parses"));
    }
    map
}

fn ip(text: &str) -> IpAddr {
    IpAddr::from_str(text).expect("parses an IP")
}

#[test]
fn unix_peer_uses_real_ip() {
    let resolved = resolve(Peer::Unix, &headers(&[("x-real-ip", "203.0.113.9")]), false);
    assert_eq!(resolved.peer, Peer::Unix, "the peer stays Unix");
    assert!(resolved.via_proxy, "a Unix socket is a local proxy");
    assert_eq!(
        resolved.client,
        Some(ip("203.0.113.9")),
        "X-Real-IP names the client"
    );
}

#[test]
fn loopback_tcp_uses_last_forwarded_for() {
    let peer = Peer::Tcp(ip("127.0.0.1"));
    let resolved = resolve(
        peer,
        &headers(&[("x-forwarded-for", "203.0.113.1, 203.0.113.2")]),
        false,
    );
    assert!(resolved.via_proxy, "a loopback peer is a local proxy");
    assert_eq!(
        resolved.client,
        Some(ip("203.0.113.2")),
        "the last X-Forwarded-For entry names the client"
    );
}

#[test]
fn public_tcp_ignores_forwarded_headers() {
    let peer = Peer::Tcp(ip("203.0.113.7"));
    let resolved = resolve(
        peer,
        &headers(&[("x-real-ip", "192.0.2.1"), ("x-forwarded-for", "192.0.2.2")]),
        false,
    );
    assert!(!resolved.via_proxy, "a public peer is never a proxy");
    assert_eq!(
        resolved.client,
        Some(ip("203.0.113.7")),
        "the peer counts as itself"
    );
}

#[test]
fn garbage_headers_fall_back_to_peer() {
    let peer = Peer::Tcp(ip("127.0.0.1"));
    let resolved = resolve(
        peer,
        &headers(&[("x-real-ip", "not-an-ip"), ("x-forwarded-for", "garbage,")]),
        false,
    );
    assert!(resolved.via_proxy);
    assert_eq!(
        resolved.client,
        Some(ip("127.0.0.1")),
        "unparsable headers fall back to the peer address"
    );
}

#[test]
fn unix_without_headers_has_no_address() {
    let resolved = resolve(Peer::Unix, &headers(&[]), false);
    assert!(resolved.via_proxy);
    assert_eq!(
        resolved.client, None,
        "an unnamed Unix client has no address"
    );
}

#[test]
fn unknown_peer_has_no_address_and_no_proxy() {
    let resolved = resolve(
        Peer::Unknown,
        &headers(&[("x-real-ip", "203.0.113.9")]),
        false,
    );
    assert!(!resolved.via_proxy, "no connection info is not a proxy");
    assert_eq!(resolved.client, None);
}

#[test]
fn trust_extra_trusts_non_loopback_tcp() {
    let peer = Peer::Tcp(ip("192.168.1.5"));
    let resolved = resolve(peer, &headers(&[("x-real-ip", "203.0.113.9")]), true);
    assert!(
        resolved.via_proxy,
        "the flag adds trust for a non-loopback TCP peer"
    );
    assert_eq!(resolved.client, Some(ip("203.0.113.9")));
}

#[test]
fn trust_extra_off_ignores_non_loopback_tcp_headers() {
    let peer = Peer::Tcp(ip("192.168.1.5"));
    let resolved = resolve(peer, &headers(&[("x-real-ip", "203.0.113.9")]), false);
    assert!(
        !resolved.via_proxy,
        "without the flag the peer is not trusted"
    );
    assert_eq!(resolved.client, Some(ip("192.168.1.5")));
}

#[test]
fn real_ip_wins_over_forwarded_for() {
    let resolved = resolve(
        Peer::Unix,
        &headers(&[
            ("x-real-ip", "203.0.113.9"),
            ("x-forwarded-for", "203.0.113.3"),
        ]),
        false,
    );
    assert_eq!(resolved.client, Some(ip("203.0.113.9")));
}

#[test]
fn unparseable_real_ip_falls_back_to_forwarded_for() {
    let resolved = resolve(
        Peer::Unix,
        &headers(&[
            ("x-real-ip", "not-an-ip"),
            ("x-forwarded-for", "203.0.113.3"),
        ]),
        false,
    );
    assert_eq!(resolved.client, Some(ip("203.0.113.3")));
}
